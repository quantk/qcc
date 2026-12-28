// One recording at a time, for whichever thread's composer started it. The phases are
// `state/voiceInput.ts`'s; this is the part that talks to the microphone and the daemon.

import { useSyncExternalStore } from "react";

import type { VoiceRecognizer } from "../../api/protocol.gen";
import { insertIntoComposer } from "../../state/composerInput";
import { type Microphone, saveMicrophone, savedMicrophone } from "../../state/microphones";
import { store } from "../../state/store";
import {
  HEARD_LEVEL,
  VOICE_IDLE,
  VOICE_MAX_SECONDS,
  type VoiceEvent,
  type VoiceState,
  loudness,
  microphoneError,
  microphoneSilent,
  nextVoiceState,
  recognizerInUse,
} from "../../state/voiceInput";
import { errorMessage } from "../../util/format";
import { Capture, type Encoded } from "./capture";
import { type LiveNews, LiveSession, joined } from "./liveSession";
import { voiceStatus } from "./status";

const FAILURE_SHOWN_MS = 6_000;
/** More than the widest wave has room for. */
const LEVELS_KEPT = 600;
/** Samples in 50 ms. */
const PIECE = 800;

/** A recording as it is held to be tried again: in memory only, for as long as the window lives. */
type Recording = { pcm: Int16Array; encoded: Encoded | null };

export type VoiceSnapshot = VoiceState & {
  live: LiveNews | null;
  /** The name of the recognizer at work. */
  recognizer: string | null;
  microphone: { label: string; missing: string | null } | null;
  /** Nothing has been heard for so long that the microphone may be the wrong one. */
  silent: boolean;
  /** Text stopped coming, though the recording goes on. */
  trouble: string | null;
};

const NOTHING_RECORDED = { live: null, recognizer: null, microphone: null, silent: false, trouble: null };

function blobBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ""));
    reader.onerror = () => reject(reader.error ?? new Error("the recording could not be read"));
    reader.readAsDataURL(blob);
  });
}

class VoiceRecorder {
  private snapshot: VoiceSnapshot = { ...VOICE_IDLE, ...NOTHING_RECORDED };
  private listeners = new Set<() => void>();
  private kept = new Map<string, Recording>();
  private capture: Capture | null = null;
  private live: LiveSession | null = null;
  private pcm: Int16Array[] = [];
  private startedAt = 0;
  private heardAt: number | null = null;
  private limit: ReturnType<typeof setTimeout> | undefined;
  // Bumped by every start and cancel, so an answer for a recording given up on is dropped.
  private session = 0;

  /** How loud each 50 ms of the recording was. Read while drawing: too frequent for the snapshot. */
  levels: number[] = [];

  getSnapshot = (): VoiceSnapshot => this.snapshot;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private show(change: Partial<VoiceSnapshot>) {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }

  private dispatch(event: VoiceEvent, change: Partial<VoiceSnapshot> = {}) {
    const { current, failures } = this.snapshot;
    const state = { current, failures };
    const next = nextVoiceState(state, event);
    if (next !== state) this.show({ ...next, ...change });
  }

  private busy(): boolean {
    return this.snapshot.current.phase !== "idle";
  }

  async start(threadId: string): Promise<void> {
    if (this.busy()) return;
    const session = ++this.session;
    const recognizer = recognizerInUse(voiceStatus());
    this.kept.delete(threadId);
    this.levels = [];
    this.pcm = [];
    this.heardAt = null;
    this.dispatch({ type: "start", threadId }, { ...NOTHING_RECORDED, recognizer: recognizer?.name ?? null });
    if (recognizer?.live) this.live = this.openLive(session);
    let capture: Capture;
    try {
      const events = {
        onSound: (pcm: Int16Array) => session === this.session && this.heard(pcm),
        onSource: (microphone: { label: string; missing: string | null }) => {
          if (session === this.session) this.show({ microphone });
        },
        onBroken: (error: unknown) => {
          if (session !== this.session) return;
          this.show({ trouble: microphoneError(error) });
        },
      };
      capture = await Capture.open(savedMicrophone(), events, true);
    } catch (error) {
      return this.fail(session, { message: microphoneError(error), kept: false, local: true });
    }
    // The user may have let go or given up while the microphone opened.
    const opening = this.snapshot.current;
    if (session !== this.session || opening.phase !== "opening") return capture.close();
    this.capture = capture;
    this.startedAt = Date.now();
    this.dispatch({ type: "opened", at: this.startedAt });
    this.limit = setTimeout(() => this.stop(), VOICE_MAX_SECONDS * 1000);
    if (opening.stopWhenOpen) this.stop();
  }

  private openLive(session: number): LiveSession {
    return new LiveSession(
      (live) => session === this.session && this.show({ live }),
      (error) => session === this.session && this.show({ trouble: errorMessage(error) }),
    );
  }

  private heard(pcm: Int16Array) {
    this.pcm.push(pcm);
    this.live?.send(pcm);
    const level = loudness(pcm);
    this.levels.push(level);
    if (this.levels.length > LEVELS_KEPT) this.levels.shift();
    if (this.snapshot.current.phase !== "recording") return;
    const now = Date.now();
    if (level > HEARD_LEVEL) this.heardAt = now;
    const silent = microphoneSilent(this.startedAt, this.heardAt, now);
    if (silent !== this.snapshot.silent) this.show({ silent });
  }

  /** From now on this one, for the recording that goes on too. */
  useMicrophone(microphone: Microphone | null): void {
    saveMicrophone(microphone);
    this.startedAt = Date.now();
    this.heardAt = null;
    this.show({ silent: false, trouble: null });
    void this.capture?.switchTo(microphone);
  }

  /** Ends the recording and turns it into text; while the microphone opens, as soon as it has. */
  stop(): void {
    const { current } = this.snapshot;
    const { capture, session } = this;
    if (current.phase === "opening") return this.dispatch({ type: "stop" });
    if (current.phase !== "recording" || !capture) return;
    clearTimeout(this.limit);
    this.dispatch({ type: "stop" }, { silent: false, trouble: null });
    void (async () => {
      const encoded = await capture.finish();
      if (session !== this.session) return;
      this.capture = null;
      const recording = { pcm: joined(this.pcm), encoded };
      this.pcm = [];
      const live = this.live;
      await this.recognize(session, current.threadId, recording, live);
    })();
  }

  /** The kept recording once more, with the recognizer chosen now. */
  retry(threadId: string): void {
    const recording = this.kept.get(threadId);
    if (this.busy() || !recording) return;
    const session = ++this.session;
    const recognizer = recognizerInUse(voiceStatus());
    this.dispatch({ type: "retry", threadId }, { ...NOTHING_RECORDED, recognizer: recognizer?.name ?? null });
    this.kept.delete(threadId);
    this.levels = [];
    for (let at = Math.max(0, recording.pcm.length - LEVELS_KEPT * PIECE); at < recording.pcm.length; at += PIECE) {
      this.levels.push(loudness(recording.pcm.subarray(at, at + PIECE)));
    }
    void this.recognize(session, threadId, recording, null);
  }

  private async recognize(session: number, threadId: string, recording: Recording, live: LiveSession | null) {
    const recognizer = recognizerInUse(voiceStatus());
    // A recording begun with a recognizer here stays with it, whatever was chosen meanwhile.
    const local = live !== null || recognizer?.local === true;
    try {
      if (recording.pcm.length === 0) throw new Error("Nothing was recorded.");
      const text = (await (live ? live.finish() : this.whole(session, recording, recognizer))).trim();
      if (session !== this.session) return;
      this.live = null;
      if (text === "") return this.fail(session, { message: "No speech was heard.", kept: false, local });
      this.dispatch({ type: "transcribed" }, NOTHING_RECORDED);
      insertIntoComposer(threadId, text, { highlight: true });
    } catch (error) {
      if (session !== this.session) return;
      const kept = recording.pcm.length > 0;
      if (kept) this.kept.set(threadId, recording);
      this.fail(session, { message: errorMessage(error), kept, local });
    }
  }

  private async whole(session: number, recording: Recording, recognizer: VoiceRecognizer | undefined): Promise<string> {
    if (!recognizer) throw new Error(voiceStatus()?.reason ?? "Voice input is not set up.");
    if (recognizer.live) {
      const live = this.openLive(session);
      this.live = live;
      live.send(recording.pcm);
      return live.finish();
    }
    if (!recording.encoded) throw new Error(`${recognizer.name} cannot take a recording made here.`);
    const { blob, mime } = recording.encoded;
    const audio = await blobBase64(blob);
    return (await store().api.call("voice.transcribe", { audio, mime })).text;
  }

  /** Drops the recording, also while it is turned into text. */
  cancel(): void {
    if (!this.busy()) return;
    this.session++;
    this.release();
    this.dispatch({ type: "cancel" }, NOTHING_RECORDED);
  }

  dismiss(threadId: string): void {
    this.kept.delete(threadId);
    this.dispatch({ type: "dismiss", threadId });
  }

  private fail(session: number, failure: { message: string; kept: boolean; local: boolean }) {
    if (session !== this.session) return;
    const { current } = this.snapshot;
    this.release();
    this.dispatch({ type: "failed", ...failure }, NOTHING_RECORDED);
    if (failure.kept || current.phase === "idle") return;
    const shown = this.snapshot.failures[current.threadId];
    setTimeout(() => {
      if (this.snapshot.failures[current.threadId] === shown) this.dismiss(current.threadId);
    }, FAILURE_SHOWN_MS);
  }

  private release() {
    clearTimeout(this.limit);
    this.capture?.close();
    this.live?.cancel();
    this.capture = null;
    this.live = null;
    this.pcm = [];
  }
}

export const voiceRecorder = new VoiceRecorder();

export function useVoice(): VoiceSnapshot {
  return useSyncExternalStore(voiceRecorder.subscribe, voiceRecorder.getSnapshot);
}
