// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";

import { holdToClock, startAnimationClock } from "./animationClock";

function animation(timing: { iterations: number; duration: number | string }, animationName = "pulse") {
  const updateTiming = vi.fn();
  return { animationName, startTime: 4321, effect: { getTiming: () => timing, updateTiming }, updateTiming };
}

const held = (...of: Parameters<typeof animation>) => {
  const found = animation(...of);
  holdToClock(found as unknown as Animation);
  return found;
};

describe("holdToClock", () => {
  it("gives animations of any duration steps of one length, counted from one moment", () => {
    for (const [duration, steps] of [[800, 8], [1000, 10], [1400, 14], [2000, 20]] as const) {
      const found = held({ iterations: Infinity, duration });
      expect(found.updateTiming).toHaveBeenCalledWith({ easing: `steps(${steps})` });
      expect(found.startTime).toBe(0);
    }
  });

  it("leaves what moves to do it smoothly", () => {
    for (const name of ["sweep", "spin"]) {
      const found = held({ iterations: Infinity, duration: 1000 }, name);
      expect(found.updateTiming).not.toHaveBeenCalled();
      expect(found.startTime).toBe(4321);
    }
  });

  it("leaves what is over after a while as it is", () => {
    for (const iterations of [1, 2]) {
      const found = held({ iterations, duration: 1000 });
      expect(found.updateTiming).not.toHaveBeenCalled();
      expect(found.startTime).toBe(4321);
    }
  });
});

describe("startAnimationClock", () => {
  it("takes up the animations of an element as they start", () => {
    startAnimationClock(document);
    const mark = document.body.appendChild(document.createElement("span"));
    const found = animation({ iterations: Infinity, duration: 1400 });
    mark.getAnimations = () => [found as unknown as Animation];
    mark.dispatchEvent(new Event("animationstart", { bubbles: true }));
    expect(found.startTime).toBe(0);
  });
});
