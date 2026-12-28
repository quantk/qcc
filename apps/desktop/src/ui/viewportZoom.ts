import { onTouchScreen } from "./dialogFocus";

const BASE = "width=device-width, initial-scale=1.0, viewport-fit=cover";
const PORTRAIT = "(orientation: portrait)";

/**
 * The viewport a phone's browser should lay the page out in at `zoom`: a narrower page that it
 * stretches to the screen, which is how its own zoom works. `screenWidth` is the screen's width in
 * the current orientation, in CSS pixels at 100%.
 */
export function viewportContent(zoom: number, screenWidth: number): string {
  if (zoom === 1 || !(screenWidth > 0)) return BASE;
  return `width=${Math.round(screenWidth / zoom)}, viewport-fit=cover`;
}

/**
 * Whether the interface scale goes through the viewport rather than CSS `zoom`. Under a zoomed
 * root every anchored popup is misplaced: Floating UI reads the trigger's box already zoomed and
 * writes the popup's position in zoomed CSS pixels, so the offset is scaled twice. On a phone such a
 * popup runs off the screen, the page grows past it and the browser pans the view, taking a
 * centered dialog with it. Desktop browsers ignore the viewport tag, so they keep `zoom`.
 */
export function zoomsThroughViewport(): boolean {
  return onTouchScreen();
}

let applied = 1;
let following = false;

export function zoomViewport(zoom: number) {
  applied = zoom;
  const tag = document.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (!tag) return;
  const short = Math.min(screen.width, screen.height);
  const long = Math.max(screen.width, screen.height);
  tag.content = viewportContent(zoom, matchMedia(PORTRAIT).matches ? short : long);
  if (!following) {
    following = true;
    matchMedia(PORTRAIT).addEventListener("change", () => zoomViewport(applied));
  }
}
