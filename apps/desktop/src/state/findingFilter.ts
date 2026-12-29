// Which findings of a pre-review are shown, by how serious they are. Kept with the review.

import type { Finding, Severity, ThreadPrereview } from "../api/protocol.gen";
import { severities } from "./prereview";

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

export const passes = ({ hidden, off }: FindingFilter, { severity }: Pick<Finding, "severity">): boolean => !hidden && !off.includes(severity);

export type Level = { severity: Severity; count: number; shown: boolean };

/** The levels there are findings of, skipped ones too, which stay in the code. The most serious first. */
export function levelsOf(prereview: ThreadPrereview | null | undefined): Level[] {
  const findings = prereview?.report?.findings ?? [];
  const filter = filterOf(prereview);
  return severities.flatMap((severity) => {
    const count = findings.filter((finding) => finding.severity === severity).length;
    return count > 0 ? [{ severity, count, shown: passes(filter, { severity }) }] : [];
  });
}

export const noneShown = (levels: readonly Level[]): boolean => levels.every(({ shown }) => !shown);

type Reviewed = ThreadPrereview | null | undefined;

/** One level on or off. */
export function withLevel(prereview: Reviewed, severity: Severity): FindingFilter {
  const filter = filterOf(prereview);
  const others = levelsOf(prereview).filter((level) => level.severity !== severity);
  // Out of all hidden, the one picked is what is wanted.
  if (filter.hidden) return { hidden: false, off: others.map((level) => level.severity) };
  if (filter.off.includes(severity)) return { hidden: false, off: filter.off.filter((off) => off !== severity) };
  // The last one off leaves nothing: that is hiding all, with the choice before it to go back to.
  if (noneShown(others)) return { hidden: true, off: filter.off };
  return { hidden: false, off: [...filter.off, severity] };
}

/** All hidden, or what was shown before that. */
export function withAll(prereview: Reviewed): FindingFilter {
  const filter = filterOf(prereview);
  const levels = levelsOf(prereview);
  if (!noneShown(levels)) return { hidden: true, off: filter.off };
  const back = { hidden: false, off: filter.off };
  // A new result may have none but of the levels that were off.
  return levels.some((level) => passes(back, level)) ? back : EVERYTHING;
}
