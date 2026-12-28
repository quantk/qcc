// The microphone, as pieces of sound: what recognizers take, and what the wave shows.

import { type Microphone, type Microphones, connected, microphonesOf } from "../../state/microphones";
import { VOICE_BITS_PER_SECOND, type RecorderSupport, pickVoiceMime } from "../../state/voiceInput";
import workletUrl from "./capture.worklet.js?url&no-inline";

const RATE = 16_000;
const FLUSH_TIMEOUT_MS = 1_000;
const ENCODER_TIMEOUT_MS = 5_000;

let support: RecorderSupport | null = null;

/** Asked once: it does not change while the page lives. */
export function recorderSupport(): RecorderSupport {
  support ??= {
    microphone:
      typeof navigator !== "undefined" &&
      typeof navigator.mediaDevices?.getUserMedia === "function" &&
      typeof AudioWorkletNode !== "undefined",
  };
  return support;
}

export async function listMicrophones(): Promise<Microphones> {
  return microphonesOf(await navigator.mediaDevices.enumerateDevices());
}

export function onMicrophonesChanged(listener: () => void): () => void {
  navigator.mediaDevices?.addEventListener?.("devicechange", listener);
  return () => navigator.mediaDevices?.removeEventListener?.("devicechange", listener);
}

type Source = {
  stream: MediaStream;
  label: string;
  /** The wanted microphone, when it is not connected and the system's is used instead. */
  missing: string | null;
};

async function openStream(wanted: Microphone | null): Promise<Source> {
  const get = (audio: MediaTrackConstraints | true) => navigator.mediaDevices.getUserMedia({ audio });
  const opened = (stream: MediaStream, missing: string | null): Source => ({
    stream,
    label: (stream.getAudioTracks()[0]?.label ?? "").replace(/^Default - /, "") || "the microphone",
    missing,
  });
  if (!wanted) return opened(await get(true), null);
  const found = connected(wanted, (await listMicrophones()).all);
  try {
    return opened(await get({ deviceId: { exact: found?.id ?? wanted.id } }), null);
  } catch (error) {
    const gone = error instanceof DOMException && ["OverconstrainedError", "NotFoundError"].includes(error.name);
    if (!gone) throw error;
    return opened(await get(true), wanted.label);
  }
}

function context(): AudioContext {
  try {
    return new AudioContext({ sampleRate: RATE });
  } catch {
    return new AudioContext();
  }
}

export type Encoded = { blob: Blob; mime: string };

export type CaptureEvents = {
  /** 16 kHz mono; a piece is 50 ms. */
  onSound: (pcm: Int16Array) => void;
  /** The microphone in use, at the start and whenever it changes. */
  onSource: (source: { label: string; missing: string | null }) => void;
  onBroken: (error: unknown) => void;
};

export class Capture {
  private source: MediaStreamAudioSourceNode | null = null;
  private stream: MediaStream | null = null;
  private sink: MediaStreamAudioDestinationNode | null = null;
  private encoder: MediaRecorder | null = null;
  private encoded: Blob[] = [];
  private flushed: (() => void) | null = null;
  private closed = false;
  // Bumped by every switch, so that of two quick ones the later wins.
  private wanted = 0;

  private constructor(
    private readonly audio: AudioContext,
    private readonly worklet: AudioWorkletNode,
    private readonly events: CaptureEvents,
  ) {
    worklet.port.onmessage = ({ data }: MessageEvent<Int16Array | null>) => {
      if (data) this.events.onSound(data);
      else this.flushed?.();
    };
  }

  /** `encode`: also as one compressed file, for recognizers that take whole recordings. */
  static async open(wanted: Microphone | null, events: CaptureEvents, encode: boolean): Promise<Capture> {
    const audio = context();
    try {
      const [source] = await Promise.all([openStream(wanted), audio.audioWorklet.addModule(workletUrl)]);
      const worklet = new AudioWorkletNode(audio, "qcc-capture", { numberOfOutputs: 0, channelCount: 1, channelCountMode: "explicit" });
      const capture = new Capture(audio, worklet, events);
      if (encode) capture.encode();
      capture.use(source);
      await audio.resume();
      return capture;
    } catch (error) {
      void audio.close();
      throw error;
    }
  }

  private encode() {
    const mime = typeof MediaRecorder === "undefined" ? null : pickVoiceMime((type) => MediaRecorder.isTypeSupported(type));
    if (!mime) return;
    // Fed by the graph and not by the microphone, so that it lives through a change of microphones.
    const sink = this.audio.createMediaStreamDestination();
    sink.channelCount = 1;
    this.sink = sink;
    this.encoder = new MediaRecorder(sink.stream, { mimeType: mime, audioBitsPerSecond: VOICE_BITS_PER_SECOND });
    this.encoder.ondataavailable = ({ data }) => {
      if (data.size > 0) this.encoded.push(data);
    };
    this.encoder.start();
  }

  private use({ stream, label, missing }: Source) {
    this.release();
    this.stream = stream;
    this.source = this.audio.createMediaStreamSource(stream);
    this.source.connect(this.worklet);
    if (this.sink) this.source.connect(this.sink);
    for (const track of stream.getAudioTracks()) {
      track.onended = () => {
        // Unplugged: what the system has instead goes on with the recording.
        if (this.stream === stream) void this.switchTo(null, label);
      };
    }
    this.events.onSource({ label, missing });
  }

  async switchTo(wanted: Microphone | null, lost: string | null = null): Promise<void> {
    const turn = ++this.wanted;
    try {
      const source = await openStream(wanted);
      if (this.closed || turn !== this.wanted) return stop(source.stream);
      this.use(lost ? { ...source, missing: lost } : source);
    } catch (error) {
      if (!this.closed && turn === this.wanted) this.events.onBroken(error);
    }
  }

  /** The last of the sound is handed over before this ends. */
  async finish(): Promise<Encoded | null> {
    await within(FLUSH_TIMEOUT_MS, (done) => {
      this.flushed = () => done(undefined);
      this.worklet.port.postMessage("flush");
    });
    const encoder = this.encoder;
    const blob = encoder
      ? await within<Blob>(ENCODER_TIMEOUT_MS, (done) => {
          encoder.onstop = () => done(new Blob(this.encoded, { type: encoder.mimeType }));
          encoder.stop();
        })
      : undefined;
    this.close();
    return encoder && blob && blob.size > 0 ? { blob, mime: encoder.mimeType } : null;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.encoder && this.encoder.state !== "inactive") {
      this.encoder.onstop = null;
      this.encoder.stop();
    }
    this.release();
    this.worklet.port.onmessage = null;
    void this.audio.close();
  }

  private release() {
    this.source?.disconnect();
    this.source = null;
    const stream = this.stream;
    this.stream = null;
    if (stream) stop(stream);
  }
}

function stop(stream: MediaStream) {
  for (const track of stream.getTracks()) {
    track.onended = null;
    track.stop();
  }
}

/** An engine that never answers does not keep the user waiting. */
function within<T>(ms: number, start: (done: (value: T | undefined) => void) => void): Promise<T | undefined> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(undefined), ms);
    start((value) => {
      clearTimeout(timer);
      resolve(value);
    });
  });
}
