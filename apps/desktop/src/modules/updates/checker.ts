import { useSyncExternalStore } from "react";

import { backend } from "../../api/backend";
import { latestRelease } from "../../api/releases";
import { type Release, newerRelease, releaseOf } from "../../state/updates";

const CHECK_EVERY_MS = 60 * 60 * 1000;

export type UpdateState = {
  /** Null until the app has said. */
  current: string | null;
  /** A newer release than the running one. */
  update: Release | null;
  checking: boolean;
  /** When GitHub last answered with a release. */
  checkedAt: number | null;
};

/** Checking starts only where the backend has updates. */
const appVersion = (): Promise<string> => backend!.version();

let state: UpdateState = { current: null, update: null, checking: false, checkedAt: null };
const listeners = new Set<() => void>();

function set(patch: Partial<UpdateState>): void {
  state = { ...state, ...patch };
  for (const listener of listeners) listener();
}

export function useUpdates(): UpdateState {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => state,
  );
}

/**
 * A failed check keeps what the last one found and says nothing: offline or rate-limited, the
 * next hour tries again.
 */
export async function checkForUpdates(): Promise<void> {
  if (state.checking) return;
  set({ checking: true });
  try {
    const current = state.current ?? (await appVersion());
    const release = releaseOf(await latestRelease());
    if (release) set({ current, update: newerRelease(current, release), checkedAt: Date.now() });
    else set({ current });
  } catch {
    // Silent on purpose, see above.
  } finally {
    set({ checking: false });
  }
}

/** Checks now and then every hour; the returned function stops it. */
export function startChecking(): () => void {
  void appVersion().then(
    (current) => set({ current }),
    () => {},
  );
  void checkForUpdates();
  const timer = setInterval(() => void checkForUpdates(), CHECK_EVERY_MS);
  return () => clearInterval(timer);
}
