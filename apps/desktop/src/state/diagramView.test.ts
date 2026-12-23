import { describe, expect, it } from "vitest";

import { fit, pan, pinch, wheelFactor, zoomAt } from "./diagramView";

const viewport = { width: 1048, height: 648 };
const wide = { width: 2000, height: 300 };

describe("fit", () => {
  it("shows the whole diagram centered with a margin", () => {
    expect(fit(wide, viewport)).toEqual({ scale: 0.5, x: 24, y: 249 });
  });

  it("enlarges a small diagram only so far", () => {
    expect(fit({ width: 100, height: 100 }, viewport).scale).toBe(2);
  });
});

describe("zoomAt", () => {
  it("keeps the point under the cursor", () => {
    const view = fit(wide, viewport);
    const at = { x: 300, y: 320 };
    const zoomed = zoomAt(view, 2, at, wide, viewport);
    expect(zoomed.scale).toBe(1);
    expect((at.x - zoomed.x) / zoomed.scale).toBeCloseTo((at.x - view.x) / view.scale);
    expect((at.y - zoomed.y) / zoomed.scale).toBeCloseTo((at.y - view.y) / view.scale);
  });

  it("stays within limits", () => {
    const view = fit(wide, viewport);
    const center = { x: 524, y: 324 };
    expect(zoomAt(view, 1000, center, wide, viewport).scale).toBe(8);
    expect(zoomAt(view, 0.0001, center, wide, viewport).scale).toBe(0.1);
  });

  it("lets a huge diagram go back to fitting", () => {
    const huge = { width: 100_000, height: 300 };
    const view = fit(huge, viewport);
    expect(zoomAt(view, 0.5, { x: 0, y: 0 }, huge, viewport).scale).toBeCloseTo(view.scale);
  });
});

describe("pan", () => {
  it("moves the diagram but never all of it out of sight", () => {
    const view = { scale: 1, x: 0, y: 0 };
    expect(pan(view, { x: 10, y: -5 }, wide, viewport)).toEqual({ scale: 1, x: 10, y: -5 });
    expect(pan(view, { x: -9000, y: 9000 }, wide, viewport)).toEqual({ scale: 1, x: 48 - 2000, y: 648 - 48 });
  });
});

describe("pinch", () => {
  it("zooms by the spread of the fingers around their middle", () => {
    const view = { scale: 1, x: 0, y: 0 };
    const zoomed = pinch(
      view,
      [{ x: 400, y: 100 }, { x: 600, y: 100 }],
      [{ x: 300, y: 100 }, { x: 700, y: 100 }],
      wide,
      viewport,
    );
    expect(zoomed).toEqual({ scale: 2, x: -500, y: -100 });
  });
});

describe("wheelFactor", () => {
  it("zooms in scrolling up and out scrolling down, evenly", () => {
    expect(wheelFactor(-100, 0, false)).toBeGreaterThan(1);
    expect(wheelFactor(-100, 0, false) * wheelFactor(100, 0, false)).toBeCloseTo(1);
  });

  it("reads lines as pixels and limits a notch with Ctrl", () => {
    expect(wheelFactor(3, 1, false)).toBeCloseTo(wheelFactor(48, 0, false));
    expect(wheelFactor(-100, 0, true)).toBeCloseTo(Math.exp(0.25));
  });
});
