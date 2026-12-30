import { useEffect, useState } from "react";

import { type Silence, untilSilence } from "../../state/liveSteps";

/** The time, brought up to date only when what is said of the silence changes. */
export function useSilenceClock(watched: Silence | null): number {
  const [now, setNow] = useState(Date.now);
  const since = watched?.since;
  const limit = watched?.limit;
  useEffect(() => {
    if (since === undefined || limit === undefined) return;
    const timer = setTimeout(() => setNow(Date.now()), untilSilence(since, limit, Date.now()));
    return () => clearTimeout(timer);
  }, [since, limit, now]);
  return now;
}
