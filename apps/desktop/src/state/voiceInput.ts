// Voice input into the composer: what is recorded, when the button shows, what each step is
// called. The recorder itself lives in `modules/voice-input`.

import type { VoiceRecognizer, VoiceStatusResult } from "../api/protocol.gen";
import { insertAt } from "./composerInput";

/** Tried in order; the app and Chrome record the first, Safari the second. */
export const VOICE_MIME_TYPES = ["audio/webm;codecs=opus", "audio/mp4"] as const;

/** Plenty for speech; a minute is about 240 KB. */
export const VOICE_BITS_PER_SECOND = 32_000;

/** A recording stops by itself after this long, and is transcribed. */
export const VOICE_MAX_SECONDS = 180;

/** For the last of it the clock counts down. */
const VOICE_ENDING_SECONDS = 30;

/** Held shorter than this, the shortcut toggles recording instead of holding it. */
export const VOICE_TAP_MS = 350;

export const VOICE_SHORTCUT_LABEL = "Ctrl+Shift+Space";

export function pickVoiceMime(isTypeSupported: (type: string) => boolean): string | null {
  for (const type of VOICE_MIME_TYPES) {
    try {
      if (isTypeSupported(type)) return type;
    } catch {
      // Some engines throw on a type they do not parse.
    }
  }
  return null;
}

/** Whether this page can record at all: outside a secure context (a remote app over plain HTTP) it cannot. */
export type RecorderSupport = { microphone: boolean };

/**
 * What the microphone button does: `hidden` where it could not work, `setUp` leads to the
 * settings while no recognizer can be used.
 */
export type VoiceOffer = "hidden" | "setUp" | "ready";

export function voiceOffer(support: RecorderSupport, status: VoiceStatusResult | null): VoiceOffer {
  if (!support.microphone || !status || status.recognizers.length === 0) return "hidden";
  return recognizerInUse(status) ? "ready" : "setUp";
}

export function chosenRecognizer(status: VoiceStatusResult | null): VoiceRecognizer | undefined {
  const chosen = status?.chosen;
  if (!chosen) return undefined;
  return status.recognizers.find((one) => one.plugin === chosen.plugin && one.id === chosen.recognizer);
}

/** The chosen one, if it can be used now. */
export function recognizerInUse(status: VoiceStatusResult | null): VoiceRecognizer | undefined {
  return status?.reason ? undefined : chosenRecognizer(status);
}

/** The voice shortcut: Space with Ctrl (or Cmd) and Shift, nothing else. */
export function isVoiceKey(event: Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">): boolean {
  const space = event.code === "Space" || event.key === " ";
  return space && (event.ctrlKey || event.metaKey) && event.shiftKey && !event.altKey;
}

/** Whether a released key ends holding the shortcut. */
export function endsVoiceHold(event: Pick<KeyboardEvent, "code" | "key">): boolean {
  return event.code === "Space" || event.key === " " || ["Control", "Meta", "Shift"].includes(event.key);
}

/** One recording at a time in the whole window. */
export type VoicePhase =
  | { phase: "idle" }
  /** Waiting for the microphone. `stopWhenOpen`: the user let go before it opened. */
  | { phase: "opening"; threadId: string; stopWhenOpen: boolean }
  | { phase: "recording"; threadId: string; since: number }
  | { phase: "transcribing"; threadId: string };

export type VoiceFailure = {
  message: string;
  /** The recording is still there to be tried again. */
  kept: boolean;
  /** It was meant for a recognizer on this computer, so it went nowhere. */
  local: boolean;
};

/** `failures` are by thread: each waits in its own composer until tried again or dismissed. */
export type VoiceState = { current: VoicePhase; failures: Readonly<Record<string, VoiceFailure>> };

export const VOICE_IDLE: VoiceState = { current: { phase: "idle" }, failures: {} };

export type VoiceEvent =
  | { type: "start"; threadId: string }
  | { type: "opened"; at: number }
  | { type: "stop" }
  | { type: "cancel" }
  | { type: "transcribed" }
  | ({ type: "failed" } & VoiceFailure)
  | { type: "retry"; threadId: string }
  | { type: "dismiss"; threadId: string };

function without(failures: VoiceState["failures"], threadId: string): VoiceState["failures"] {
  if (!(threadId in failures)) return failures;
  const { [threadId]: _, ...rest } = failures;
  return rest;
}

/** An event that does not fit the phase changes nothing. */
export function nextVoiceState(state: VoiceState, event: VoiceEvent): VoiceState {
  const { current, failures } = state;
  switch (event.type) {
    case "start":
      if (current.phase !== "idle") return state;
      return {
        current: { phase: "opening", threadId: event.threadId, stopWhenOpen: false },
        failures: without(failures, event.threadId),
      };
    case "opened":
      if (current.phase !== "opening") return state;
      return { current: { phase: "recording", threadId: current.threadId, since: event.at }, failures };
    case "stop":
      if (current.phase === "opening") return { current: { ...current, stopWhenOpen: true }, failures };
      if (current.phase !== "recording") return state;
      return { current: { phase: "transcribing", threadId: current.threadId }, failures };
    case "cancel":
      return current.phase === "idle" ? state : { current: { phase: "idle" }, failures };
    case "transcribed":
      return current.phase === "transcribing" ? { current: { phase: "idle" }, failures } : state;
    case "failed": {
      if (current.phase === "idle") return state;
      const { message, kept, local } = event;
      return { current: { phase: "idle" }, failures: { ...failures, [current.threadId]: { message, kept, local } } };
    }
    case "retry":
      if (current.phase !== "idle" || !failures[event.threadId]?.kept) return state;
      return {
        current: { phase: "transcribing", threadId: event.threadId },
        failures: without(failures, event.threadId),
      };
    case "dismiss": {
      const rest = without(failures, event.threadId);
      return rest === failures ? state : { current, failures: rest };
    }
  }
}

/** A short sentence for what went wrong while opening the microphone or recording. */
export function microphoneError(error: unknown): string {
  const name = typeof error === "object" && error !== null && "name" in error ? String(error.name) : "";
  switch (name) {
    case "NotAllowedError":
    case "SecurityError":
      return "Microphone access was refused.";
    case "NotFoundError":
    case "OverconstrainedError":
      return "No microphone was found.";
    case "NotReadableError":
    case "AbortError":
      return "The microphone is busy or could not be opened.";
    default:
      return "The microphone could not be used.";
  }
}

/** `0:07`, `2:30`. */
export function formatVoiceElapsed(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** What the clock of a recording shows; `ending`: how much is left instead of how long it goes. */
export function voiceClock(elapsedMs: number): { label: string; ending: boolean } {
  const left = VOICE_MAX_SECONDS * 1000 - elapsedMs;
  if (left > VOICE_ENDING_SECONDS * 1000) return { label: formatVoiceElapsed(elapsedMs), ending: false };
  return { label: `${formatVoiceElapsed(Math.ceil(left / 1000) * 1000)} left`, ending: true };
}

/** Text the recognizer has while the user speaks; `draft` may still change. */
export type LiveSpeech = { committed: string; draft: string };

export type LiveWord = { text: string; draft: boolean };

export function liveWords({ committed, draft }: LiveSpeech): LiveWord[] {
  const words = (text: string, draft: boolean) =>
    text.split(/\s+/).filter(Boolean).map((word) => ({ text: word, draft }));
  return [...words(committed, false), ...words(draft, true)];
}

/** The field's text around where the spoken text will go, with the spaces it will get. */
export function aroundSpeech(text: string, start: number, end: number, live: LiveSpeech): { before: string; after: string } {
  const spoken = liveWords(live).map((word) => word.text).join(" ");
  if (!spoken) return { before: text, after: "" };
  const placed = insertAt(text, start, end, spoken);
  return { before: placed.text.slice(0, placed.caret - spoken.length), after: placed.text.slice(placed.caret) };
}

const QUIETEST_DB = -52;
const LOUDEST_DB = -9;

/** How loud a piece of sound is, from 0 to 1, in the steps an ear hears. */
export function loudness(pcm: Int16Array): number {
  if (pcm.length === 0) return 0;
  let sum = 0;
  for (const sample of pcm) sum += (sample / 32768) ** 2;
  const db = 10 * Math.log10(sum / pcm.length + 1e-12);
  return Math.min(1, Math.max(0, (db - QUIETEST_DB) / (LOUDEST_DB - QUIETEST_DB)));
}

/** Louder than this is taken for a sound; a muted or wrong microphone stays under it. */
export const HEARD_LEVEL = 0.08;
const SILENT_FROM_START_MS = 4_000;
// The user may stop to think, and noise suppression makes that pause a perfect silence.
const SILENT_AFTER_SOUND_MS = 10_000;

/** Whether to ask if the right microphone is on. */
export function microphoneSilent(since: number, heardAt: number | null, now: number): boolean {
  return heardAt === null ? now - since >= SILENT_FROM_START_MS : now - heardAt >= SILENT_AFTER_SOUND_MS;
}
