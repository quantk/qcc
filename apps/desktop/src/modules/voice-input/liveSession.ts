// A recording a recognizer hears while it goes on (`voice.open`).

import type { VoiceLiveStage } from "../../api/protocol.gen";
import type { LiveSpeech } from "../../state/spokenText";
import { store } from "../../state/store";

export type LiveNews = LiveSpeech & { stage: VoiceLiveStage };

/** Sent at once: a request each 100 ms is not much, and the recognizer needs no finer steps. */
const SENT_SAMPLES = 1_600;
/** A whole recording goes in bigger pieces. */
const RESENT_SAMPLES = 32_000;

function base64(pcm: Int16Array): string {
  const bytes = new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength);
  let text = "";
  for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(text);
}

export function joined(pieces: readonly Int16Array[]): Int16Array {
  const all = new Int16Array(pieces.reduce((length, piece) => length + piece.length, 0));
  let at = 0;
  for (const piece of pieces) {
    all.set(piece, at);
    at += piece.length;
  }
  return all;
}

export class LiveSession {
  private readonly opened: Promise<number>;
  private readonly unsubscribe: () => void;
  private recording: number | null = null;
  private waiting: Int16Array[] = [];
  private waitingSamples = 0;
  private over = false;

  constructor(news: (live: LiveNews) => void, failed: (error: unknown) => void) {
    const { api } = store();
    this.unsubscribe = api.onNotification((notification) => {
      if (notification.method !== "voice.live" || this.over) return;
      const { recording, committed, draft, stage } = notification.params;
      // Only one recording goes on at a time, so what comes before its id is known is its own.
      if (this.recording === null || this.recording === recording) news({ committed, draft, stage });
    });
    this.opened = api.call("voice.open", {}).then(({ recording }) => {
      this.recording = recording;
      if (this.over) this.drop(recording);
      else this.pass(SENT_SAMPLES);
      return recording;
    });
    this.opened.catch((error: unknown) => {
      if (!this.over) failed(error);
    });
  }

  send(pcm: Int16Array): void {
    this.waiting.push(pcm);
    this.waitingSamples += pcm.length;
    this.pass(SENT_SAMPLES);
  }

  private pass(least: number) {
    if (this.recording === null || this.waitingSamples < Math.max(1, least)) return;
    const { api } = store();
    const pcm = joined(this.waiting);
    this.waiting = [];
    this.waitingSamples = 0;
    for (let at = 0; at < pcm.length; at += RESENT_SAMPLES) {
      const params = { recording: this.recording, pcm: base64(pcm.subarray(at, at + RESENT_SAMPLES)) };
      // What went wrong with it is told when the text is asked for.
      api.call("voice.audio", params).catch(() => {});
    }
  }

  async finish(): Promise<string> {
    try {
      const recording = await this.opened;
      this.pass(0);
      return (await store().api.call("voice.finish", { recording })).text;
    } finally {
      this.over = true;
      this.unsubscribe();
    }
  }

  cancel(): void {
    if (this.over) return;
    this.over = true;
    this.unsubscribe();
    if (this.recording !== null) this.drop(this.recording);
  }

  private drop(recording: number) {
    store().api.call("voice.cancel", { recording }).catch(() => {});
  }
}
