/** Milliseconds between two steps of an endless animation: ten frames a second. */
export const TICK = 100;

/** The keyframes of `animate-spin`: an arrow that turns while a list is read again, for a moment. */
const SMOOTH = "spin";

/**
 * Holds an endless animation to one clock: a step every `TICK` since the page was opened, whatever
 * its duration and whenever it began, so that any number of them costs the frames of one. Left to
 * itself, each draws the window on every frame of the screen.
 *
 * CSS's `steps()` would not do. It cannot give animations begun at different moments one phase, so
 * their steps add up; and it steps within each keyframe segment, where Chromium does not see that
 * nothing changed and restyles a `shimmer` on every frame all the same.
 */
export function holdToClock(animation: Animation) {
  const { effect } = animation;
  if (!effect || (animation as CSSAnimation).animationName === SMOOTH) return;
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
