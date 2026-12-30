// By their severity, which threads of a review are shown. Kept with the review.

import type { Severity, ThreadPrereview } from "../api/protocol.gen";

export type FindingFilter = {
  /** None is shown; `off` waits to be gone back to. */
  hidden: boolean;
  off: readonly Severity[];
};

const NOTHING_OFF: readonly Severity[] = [];

export const EVERYTHING: FindingFilter = { hidden: false, off: NOTHING_OFF };

export function filterOf(prereview: ThreadPrereview | null | undefined): FindingFilter {
  return { hidden: prereview?.hidden ?? false, off: prereview?.hidden_severities ?? NOTHING_OFF };
}

export const passes = ({ hidden, off }: FindingFilter, severity: Severity): boolean => !hidden && !off.includes(severity);

/** One there are threads of. The most serious first. */
export type Level = { severity: Severity; count: number };

type Levels = readonly Pick<Level, "severity">[];

export const noneShown = (filter: FindingFilter, levels: Levels): boolean => !levels.some(({ severity }) => passes(filter, severity));

/** One level on or off. */
export function withLevel(filter: FindingFilter, levels: Levels, severity: Severity): FindingFilter {
  const others = levels.filter((level) => level.severity !== severity);
  // Out of all hidden, the one picked is what is wanted.
  if (filter.hidden) return { hidden: false, off: others.map((level) => level.severity) };
  if (filter.off.includes(severity)) return { hidden: false, off: filter.off.filter((off) => off !== severity) };
  // The last one off leaves nothing: that is hiding all, with the choice before it to go back to.
  if (noneShown(filter, others)) return { hidden: true, off: filter.off };
  return { hidden: false, off: [...filter.off, severity] };
}

/** All hidden, or what was shown before that. */
export function withAll(filter: FindingFilter, levels: Levels): FindingFilter {
  if (!noneShown(filter, levels)) return { hidden: true, off: filter.off };
  const back = { hidden: false, off: filter.off };
  // There may be none now but of the levels that were off.
  return noneShown(back, levels) ? EVERYTHING : back;
}
