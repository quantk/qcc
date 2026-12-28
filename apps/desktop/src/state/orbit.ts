// Pure: the camera that turns around a model. The model is drawn scaled into a sphere of
// radius 1 about the origin, so nothing here depends on its size. Y is up.

export type Vec3 = readonly [number, number, number];
export type Orbit = { yaw: number; pitch: number; distance: number; target: Vec3 };

/** Vertical, in degrees. */
export const FOV = 30;

const MARGIN = 1.02;
const RADIANS_PER_PIXEL = 0.008;
const MAX_PITCH = (89 * Math.PI) / 180;
const NEAREST = 0.1;
const FARTHEST = 40;

const clamp = (value: number, from: number, to: number) => Math.min(Math.max(value, from), to);

/** The view from the front, a little to the side and above, that holds the whole model. */
export function homeOrbit(aspect: number): Orbit {
  const vertical = Math.tan((FOV * Math.PI) / 360);
  // A narrow view is bound by its width.
  const half = Math.atan(vertical * Math.min(aspect, 1));
  return { yaw: Math.PI / 5, pitch: Math.PI / 7, distance: MARGIN / Math.sin(half), target: [0, 0, 0] };
}

/** A drag over `dx`, `dy` pixels turns the model with it. */
export function rotate(view: Orbit, dx: number, dy: number): Orbit {
  return {
    ...view,
    yaw: view.yaw - dx * RADIANS_PER_PIXEL,
    pitch: clamp(view.pitch + dy * RADIANS_PER_PIXEL, -MAX_PITCH, MAX_PITCH),
  };
}

export function eyeOf({ yaw, pitch, distance, target }: Orbit): Vec3 {
  return [
    target[0] + distance * Math.cos(pitch) * Math.sin(yaw),
    target[1] + distance * Math.sin(pitch),
    target[2] + distance * Math.cos(pitch) * Math.cos(yaw),
  ];
}

/** A drag over `dx`, `dy` pixels of a view `height` tall keeps what it holds under the pointer. */
export function pan(view: Orbit, dx: number, dy: number, height: number): Orbit {
  const { yaw, pitch, distance, target } = view;
  const perPixel = (2 * distance * Math.tan((FOV * Math.PI) / 360)) / Math.max(height, 1);
  const right: Vec3 = [Math.cos(yaw), 0, -Math.sin(yaw)];
  const up: Vec3 = [-Math.sin(pitch) * Math.sin(yaw), Math.cos(pitch), -Math.sin(pitch) * Math.cos(yaw)];
  const move = (axis: 0 | 1 | 2) => clamp(target[axis] + (dy * up[axis] - dx * right[axis]) * perPixel, -2, 2);
  return { ...view, target: [move(0), move(1), move(2)] };
}

/** A factor above 1 comes closer. */
export function zoom(view: Orbit, factor: number): Orbit {
  return { ...view, distance: clamp(view.distance / factor, NEAREST, FARTHEST) };
}
