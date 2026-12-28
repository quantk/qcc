// What can turn speech into text now, and which of it is chosen. The daemon tells of the changes
// it knows about (`voice.updated`); others, such as an agent's sign-in, happen without qcc, so it
// is also asked again whenever voice input may be wanted.

import { useSyncExternalStore } from "react";

import type { VoiceStatusResult } from "../../api/protocol.gen";
import { store } from "../../state/store";

/** Asking more often than this gives the same answer. */
const FRESH_MS = 10_000;

let status: VoiceStatusResult | null = null;
let askedAt = 0;
let asking = false;
let again = false;
let following: unknown = null;
const listeners = new Set<() => void>();

function set(next: VoiceStatusResult | null) {
  status = next;
  for (const listener of listeners) listener();
}

function follow() {
  const { api } = store();
  if (following === api) return;
  following = api;
  api.onNotification?.((notification) => {
    if (notification.method === "voice.updated") refreshVoiceStatus(true);
  });
}

export function refreshVoiceStatus(force = false): void {
  follow();
  if (asking) {
    again ||= force;
    return;
  }
  if (!force && Date.now() - askedAt < FRESH_MS) return;
  asking = true;
  askedAt = Date.now();
  store()
    .api.call("voice.status", {})
    .then(set, () => set(null))
    .finally(() => {
      asking = false;
      if (!again) return;
      again = false;
      refreshVoiceStatus(true);
    });
}

export function voiceStatus(): VoiceStatusResult | null {
  return status;
}

export function useVoiceStatus(): VoiceStatusResult | null {
  return useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }, voiceStatus);
}
