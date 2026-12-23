/**
 * The zoom and pan of a diagram or a picture in its full-window viewer. `scale` is relative to its
 * natural size; `x` and `y` are where its top left corner is within the viewport.
 */
export type View = { scale: number; x: number; y: number };
export type Point = { x: number; y: number };
export type Size = { width: number; height: number };

const MIN_SCALE = 0.1;
const MAX_SCALE = 8;
/** A small diagram is not blown up without bound just because the window is large. */
const MAX_FIT_SCALE = 2;
const MARGIN = 24;
/** How much of the diagram stays on screen however far it is dragged. */
const KEPT = 48;
export const ZOOM_STEP = 1.25;

function fitScale(content: Size, viewport: Size): number {
  const width = Math.max(viewport.width - 2 * MARGIN, 1) / content.width;
  const height = Math.max(viewport.height - 2 * MARGIN, 1) / content.height;
  return Math.min(width, height, MAX_FIT_SCALE);
}

/** The whole diagram, centered. */
export function fit(content: Size, viewport: Size): View {
  const scale = fitScale(content, viewport);
  return {
    scale,
    x: (viewport.width - content.width * scale) / 2,
    y: (viewport.height - content.height * scale) / 2,
  };
}

function keepInSight(view: View, content: Size, viewport: Size): View {
  const clamp = (position: number, length: number, room: number) => {
    const kept = Math.min(KEPT, length, room);
    return Math.min(Math.max(position, kept - length), room - kept);
  };
  return {
    scale: view.scale,
    x: clamp(view.x, content.width * view.scale, viewport.width),
    y: clamp(view.y, content.height * view.scale, viewport.height),
  };
}

/** Scales by `factor`, leaving what is under `at` where it is. */
export function zoomAt(view: View, factor: number, at: Point, content: Size, viewport: Size): View {
  // A diagram so large that it only fits below the minimum can still be zoomed out to fit.
  const min = Math.min(MIN_SCALE, fitScale(content, viewport));
  const scale = Math.min(Math.max(view.scale * factor, min), MAX_SCALE);
  const ratio = scale / view.scale;
  const moved = { scale, x: at.x - (at.x - view.x) * ratio, y: at.y - (at.y - view.y) * ratio };
  return keepInSight(moved, content, viewport);
}

export function pan(view: View, by: Point, content: Size, viewport: Size): View {
  return keepInSight({ scale: view.scale, x: view.x + by.x, y: view.y + by.y }, content, viewport);
}

/** Two fingers moving from `from` to `to`: zoom by their spread, pan by their middle. */
export function pinch(
  view: View,
  from: readonly [Point, Point],
  to: readonly [Point, Point],
  content: Size,
  viewport: Size,
): View {
  const middle = ([a, b]: readonly [Point, Point]) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
  const spread = ([a, b]: readonly [Point, Point]) => Math.hypot(a.x - b.x, a.y - b.y);
  const before = middle(from);
  const after = middle(to);
  const moved = pan(view, { x: after.x - before.x, y: after.y - before.y }, content, viewport);
  return zoomAt(moved, spread(from) > 0 ? spread(to) / spread(from) : 1, after, content, viewport);
}

/**
 * The zoom factor of one wheel event. A touchpad pinch arrives as a wheel event with `ctrlKey`
 * and deltas of a few pixels, so it is more sensitive than a wheel's notches; the limit keeps a
 * notch with Ctrl held from jumping.
 */
export function wheelFactor(deltaY: number, deltaMode: number, ctrlKey: boolean): number {
  const pixels = deltaY * (deltaMode === 1 ? 16 : deltaMode === 2 ? 400 : 1);
  const limit = ctrlKey ? 25 : 200;
  const delta = Math.min(Math.max(pixels, -limit), limit);
  return Math.exp(-delta * (ctrlKey ? 0.01 : 0.002));
}
