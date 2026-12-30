/** Milliseconds between two steps of an endless animation: ten frames a second. */
export const TICK = 100;

/**
 * Keyframes of what moves, where ten steps a second are seen as jerks: `sweep`, and `animate-spin`
 * of an arrow that turns for a moment while a list is read again. The compositor moves both, and
 * the page paints nothing for it.
 */
const SMOOTH = new Set(["sweep", "spin"]);

/**
 * Holds an endless animation to one clock: a step every `TICK` since the page was opened, whatever
 * its duration and whenever it began, so that any number of them costs the frames of one. Left to
 * itself, each draws the window on every frame of the screen.
 *
 * CSS's `steps()` would not do. It cannot give animations begun at different moments one phase, so
 * their steps add up; and it steps within each keyframe segment, where Chromium does not see that
 * nothing changed and restyles the element on every frame all the same.
 */
export function holdToClock(animation: Animation) {
  const { effect } = animation;
  if (!effect || SMOOTH.has((animation as CSSAnimation).animationName)) return;
  const { iterations, duration } = effect.getTiming();
  // What plays a few times and is over stays smooth.
  if (iterations !== Infinity || typeof duration !== "number") return;
  effect.updateTiming({ easing: `steps(${Math.max(1, Math.round(duration / TICK))})` });
  animation.startTime = 0;
}

/** Puts every endless CSS animation of the page on the clock as it starts. */
export function startAnimationClock(page: Document) {
  page.addEventListener(
    "animationstart",
    (event) => {
      // A pseudo-element's animation is listed only with the subtree.
      (event.target as Element).getAnimations?.({ subtree: !!event.pseudoElement }).forEach(holdToClock);
    },
    true,
  );
}
