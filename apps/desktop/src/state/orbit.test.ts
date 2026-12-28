import { describe, expect, it } from "vitest";

import { FOV, eyeOf, homeOrbit, pan, rotate, zoom } from "./orbit";

describe("orbit", () => {
  it("starts far enough to hold the whole model, also in a narrow view", () => {
    const wide = homeOrbit(2);
    expect(wide.distance * Math.sin((FOV * Math.PI) / 360)).toBeGreaterThanOrEqual(1);
    expect(homeOrbit(0.5).distance).toBeGreaterThan(wide.distance);
  });

  it("turns with a drag and never over the top", () => {
    const view = homeOrbit(1);
    expect(rotate(view, 10, 0).yaw).toBeLessThan(view.yaw);
    expect(rotate(view, 0, 1e6).pitch).toBeLessThan(Math.PI / 2);
    expect(rotate(view, 0, -1e6).pitch).toBeGreaterThan(-Math.PI / 2);
  });

  it("looks at its target from its distance", () => {
    const view = { yaw: 0, pitch: 0, distance: 3, target: [1, 0, 0] as const };
    expect(eyeOf(view)).toEqual([1, 0, 3]);
  });

  it("moves the target across the view, by what the drag covers of it", () => {
    const view = { yaw: 0, pitch: 0, distance: 1 / Math.tan((FOV * Math.PI) / 360), target: [0, 0, 0] as const };
    // The view is 2 units tall, so half its height is 1 unit.
    const [x, y, z] = pan(view, 50, 50, 100).target;
    expect([x, y, z].map((value) => Math.round(value * 1000) / 1000)).toEqual([-1, 1, 0]);
  });

  it("comes closer and goes back, within bounds", () => {
    const view = homeOrbit(1);
    expect(zoom(view, 2).distance).toBeCloseTo(view.distance / 2);
    expect(zoom(view, 1e9).distance).toBeGreaterThan(0);
    expect(zoom(view, 1e-9).distance).toBeLessThan(100);
  });
});
