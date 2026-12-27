// What the keyboard mode asks of the page: whether something is being typed, what lies over the
// window, and the zones with what scrolls in them.

import { type Zone, ZONES, keyMode } from "../../state/keyMode";
import { type Scroller, scrollerIn } from "../../state/scrollers";
import { store } from "../../state/store";
import { timelineControls } from "../../state/timelineCursor";

const NOT_TYPED = new Set(["button", "checkbox", "color", "file", "image", "radio", "range", "reset", "submit"]);

/** A page of the browser counts: what is pressed there goes to it. */
export function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target instanceof HTMLInputElement) return !NOT_TYPED.has(target.type);
  // An ended terminal still has the focus, but there is nobody to type to.
  if (target instanceof HTMLTextAreaElement) return !target.readOnly;
  return target.isContentEditable || ["SELECT", "WEBVIEW", "IFRAME"].includes(target.tagName);
}

const CONTROL = "button, a[href], input, summary, [role=button], [role=tab], [role=switch], [role=checkbox], [role=radio]";

export const isControl = (target: EventTarget | null): boolean => target instanceof Element && target.closest(CONTROL) !== null;

const OVERLAY = "[role=dialog], [role=alertdialog], [role=menu], [role=listbox]";

export const inOverlay = (target: EventTarget | null): boolean => target instanceof Element && target.closest(OVERLAY) !== null;

/** A dialog, a menu or a popover: the keys are its own until it closes. */
export function overlayOpen(): boolean {
  return [...document.querySelectorAll(OVERLAY)].some((each) => !each.closest("[data-closed]") && each.getClientRects().length > 0);
}

export function zoneOf(target: EventTarget | null): Zone | null {
  // The pages lie in a layer of their own over the panel.
  if (target instanceof Element && target.tagName === "WEBVIEW") return "panel";
  const zone = target instanceof Element ? target.closest<HTMLElement>("[data-zone]")?.dataset.zone : undefined;
  return ZONES.find((each) => each === zone) ?? null;
}

const zoneElement = (zone: Zone) => document.querySelector<HTMLElement>(`[data-zone="${zone}"]`);

/** Under a side panel expanded over the thread there is nothing to go through. */
export function availableZones(): Zone[] {
  const { selected, expanded } = store().getState();
  const covered = selected !== null && (expanded[selected] ?? false);
  return ZONES.filter((zone) => zoneElement(zone) !== null && !(zone === "main" && covered));
}

export function currentZone(): Zone {
  const { zone } = keyMode.get();
  const zones = availableZones();
  return zones.includes(zone) ? zone : zones.includes("main") ? "main" : "panel";
}

const scrolls = (element: Element) =>
  element.scrollHeight > element.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(element).overflowY);

/** What `j` moves: what the focus is in, or what the zone shows most of. */
export function scrollerOf(zone: Zone): HTMLElement | null {
  const root = zoneElement(zone);
  if (!root) return null;
  const own = (element: Element) => zoneOf(element) === zone;
  for (let element = document.activeElement; element && element !== root; element = element.parentElement) {
    if (root.contains(element) && own(element) && scrolls(element)) return element as HTMLElement;
  }
  const area = (element: Element) => element.clientWidth * element.clientHeight;
  const all = [...root.querySelectorAll<HTMLElement>("*")].filter((element) => element.clientHeight > 0 && own(element) && scrolls(element));
  return all.find((element) => element.matches("[data-panel-scroll]")) ?? all.sort((a, b) => area(b) - area(a))[0] ?? null;
}

export function ownScrollerOf(zone: Zone): Scroller | null {
  const root = zoneElement(zone);
  return root && scrollerIn(root);
}

export const LIST_ROWS = "[data-group-heading], .thread-row";

export function listRows(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(".thread-list")]
    .flatMap((list) => [...list.querySelectorAll<HTMLElement>(LIST_ROWS)])
    // A folded group keeps its rows for as long as it takes to fold.
    .filter((row) => row.closest("[data-ending-style]") === null);
}

/** With what stays on top of the list out of the way. */
export function focusRow(row: HTMLElement | undefined): void {
  if (!row) return;
  row.focus({ preventScroll: true });
  const list = row.closest(".thread-list");
  if (!list) return;
  const heading = row.closest("section")?.querySelector<HTMLElement>("[data-group-top]");
  const cover = heading && !heading.contains(row) ? heading.offsetHeight : 0;
  const view = list.getBoundingClientRect();
  const box = row.getBoundingClientRect();
  if (box.top < view.top + cover) list.scrollTop += box.top - view.top - cover;
  else if (box.bottom > view.bottom) list.scrollTop += box.bottom - view.bottom + 4;
}

export function selectedRow(): HTMLElement | undefined {
  const { selected } = store().getState();
  return listRows().find((row) => selected !== null && row.closest<HTMLElement>("[data-thread-id]")?.dataset.threadId === selected);
}

/** Gives the zone the keys, and the focus where its own keys (of the changes, of a card) can hear them. */
export function enterZone(zone: Zone): void {
  keyMode.zone(zone);
  if (zone === "list") {
    focusRow(selectedRow() ?? listRows()[0]);
    return;
  }
  const controls = zone === "main" ? timelineControls() : null;
  if (controls) {
    controls.focus();
    return;
  }
  const element = scrollerOf(zone) ?? zoneElement(zone);
  if (!element) return;
  if (!element.hasAttribute("tabindex")) {
    element.tabIndex = -1;
    element.style.outline = "none";
  }
  element.focus({ preventScroll: true });
}

/** Out of a field, or back from another zone, to where letters are commands. */
export function toNormal(): void {
  const active = document.activeElement;
  const zone = isTyping(active) ? (zoneOf(active) ?? currentZone()) : "main";
  keyMode.go("normal");
  if (active instanceof HTMLElement) active.blur();
  enterZone(availableZones().includes(zone) ? zone : currentZone());
}
