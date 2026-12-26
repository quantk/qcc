// Voice input into the composer: what is recorded, when the button shows, what each step is
// called. The recorder itself (the browser's MediaRecorder) lives in `modules/voice-input`.

/** Tried in order; the app and Chrome record the first, Safari the second. */
export const VOICE_MIME_TYPES = ["audio/webm;codecs=opus", "audio/mp4"] as const;

/** Plenty for speech; a minute is about 240 KB. */
export const VOICE_BITS_PER_SECOND = 32_000;

/** A recording stops by itself after this long, and is transcribed. */
export const VOICE_MAX_SECONDS = 180;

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

/** What the page can do itself; the daemon's side is asked separately (`voice.status`). */
export type RecorderSupport = {
  /** Absent outside a secure context: a remote app over plain HTTP. */
  getUserMedia: boolean;
  mime: string | null;
};

export type VoiceAvailability = {
  /** Some plugin turns speech into text: `plugin.list` says so without asking the plugin. */
  transcriber: boolean;
  /** What `voice.status` said last; null until it answered. */
  ready: boolean | null;
};

export function voiceOffered(support: RecorderSupport, availability: VoiceAvailability): boolean {
  return support.getUserMedia && support.mime !== null && availability.transcriber && availability.ready === true;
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

export type VoicePhase =
  | { phase: "idle" }
  /** Waiting for the microphone. `stopWhenOpen`: the user let go before it opened. */
  | { phase: "opening"; threadId: string; stopWhenOpen: boolean }
  | { phase: "recording"; threadId: string; since: number }
  | { phase: "transcribing"; threadId: string }
  /** Shown beside the button until the next action or a few seconds pass. */
  | { phase: "failed"; threadId: string; message: string };

export type VoiceEvent =
  | { type: "start"; threadId: string }
  | { type: "opened"; at: number }
  | { type: "stop" }
  | { type: "cancel" }
  | { type: "transcribed" }
  | { type: "failed"; message: string }
  | { type: "dismiss" };

/** How the phase moves; an event that does not fit the phase changes nothing. */
export function nextVoicePhase(state: VoicePhase, event: VoiceEvent): VoicePhase {
  switch (event.type) {
    case "start":
      return state.phase === "idle" || state.phase === "failed"
        ? { phase: "opening", threadId: event.threadId, stopWhenOpen: false }
        : state;
    case "opened":
      return state.phase === "opening" ? { phase: "recording", threadId: state.threadId, since: event.at } : state;
    case "stop":
      if (state.phase === "opening") return { ...state, stopWhenOpen: true };
      return state.phase === "recording" ? { phase: "transcribing", threadId: state.threadId } : state;
    case "cancel":
      return state.phase === "opening" || state.phase === "recording" ? { phase: "idle" } : state;
    case "transcribed":
      return state.phase === "transcribing" ? { phase: "idle" } : state;
    case "failed":
      return state.phase === "idle" ? state : { phase: "failed", threadId: state.threadId, message: event.message };
    case "dismiss":
      return state.phase === "failed" ? { phase: "idle" } : state;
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
