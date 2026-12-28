import { describe, expect, it } from "vitest";

import type { VoiceRecognizer, VoiceStatusResult } from "../api/protocol.gen";
import {
  VOICE_IDLE,
  type VoiceEvent,
  type VoiceState,
  aroundSpeech,
  endsVoiceHold,
  formatVoiceElapsed,
  isVoiceKey,
  liveWords,
  loudness,
  microphoneError,
  microphoneSilent,
  nextVoiceState,
  pickVoiceMime,
  recognizerInUse,
  voiceClock,
  voiceOffer,
} from "./voiceInput";

const key = (code: string, mods: Partial<Record<"ctrlKey" | "metaKey" | "shiftKey" | "altKey", boolean>> = {}) => ({
  code,
  key: code === "Space" ? " " : code,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  ...mods,
});

describe("pickVoiceMime", () => {
  it("takes webm/opus first, then mp4", () => {
    expect(pickVoiceMime(() => true)).toBe("audio/webm;codecs=opus");
    expect(pickVoiceMime((type) => type === "audio/mp4")).toBe("audio/mp4");
    expect(pickVoiceMime(() => false)).toBeNull();
  });

  it("survives an engine that throws", () => {
    expect(
      pickVoiceMime((type) => {
        if (type.includes("webm")) throw new Error("unparsed");
        return true;
      }),
    ).toBe("audio/mp4");
  });
});

describe("voiceOffer", () => {
  const here = { microphone: true };
  const model: VoiceRecognizer = {
    plugin: "local", id: "m", name: "Model", description: "", local: true, live: true, state: { kind: "ready" },
  };
  const status: VoiceStatusResult = { recognizers: [model], chosen: { plugin: "local", recognizer: "m" } };

  it("is ready with a microphone and a recognizer that can be used", () => {
    expect(voiceOffer(here, status)).toBe("ready");
    expect(recognizerInUse(status)).toBe(model);
  });

  it("leads to the settings while the chosen one cannot be used", () => {
    const deleted = { ...status, reason: "Model is not on this computer." };
    expect(voiceOffer(here, deleted)).toBe("setUp");
    expect(recognizerInUse(deleted)).toBeUndefined();
    expect(voiceOffer(here, { recognizers: [model], reason: "Not set up." })).toBe("setUp");
  });

  it("is hidden where there is nothing to set up or to record with", () => {
    expect(voiceOffer({ microphone: false }, status)).toBe("hidden");
    expect(voiceOffer(here, null)).toBe("hidden");
    expect(voiceOffer(here, { recognizers: [], reason: "Not set up." })).toBe("hidden");
  });
});

describe("the voice shortcut", () => {
  it("is Ctrl or Cmd with Shift and Space", () => {
    expect(isVoiceKey(key("Space", { ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isVoiceKey(key("Space", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(isVoiceKey(key("Space", { ctrlKey: true }))).toBe(false);
    expect(isVoiceKey(key("Space", { ctrlKey: true, shiftKey: true, altKey: true }))).toBe(false);
    expect(isVoiceKey(key("KeyM", { ctrlKey: true, shiftKey: true }))).toBe(false);
  });

  it("ends a hold when any of its keys is let go", () => {
    expect(endsVoiceHold({ code: "Space", key: " " })).toBe(true);
    expect(endsVoiceHold({ code: "ShiftLeft", key: "Shift" })).toBe(true);
    expect(endsVoiceHold({ code: "ControlRight", key: "Control" })).toBe(true);
    expect(endsVoiceHold({ code: "KeyA", key: "a" })).toBe(false);
  });
});

describe("nextVoiceState", () => {
  const run = (...events: VoiceEvent[]): VoiceState => events.reduce(nextVoiceState, VOICE_IDLE);
  const start: VoiceEvent = { type: "start", threadId: "t" };
  const opened: VoiceEvent = { type: "opened", at: 5 };
  const broke: VoiceEvent = { type: "failed", message: "Model could not start", kept: true, local: true };

  it("goes from the microphone to the text", () => {
    expect(run(start).current).toEqual({ phase: "opening", threadId: "t", stopWhenOpen: false });
    expect(run(start, opened).current).toEqual({ phase: "recording", threadId: "t", since: 5 });
    expect(run(start, opened, { type: "stop" }).current).toEqual({ phase: "transcribing", threadId: "t" });
    expect(run(start, opened, { type: "stop" }, { type: "transcribed" })).toEqual(VOICE_IDLE);
  });

  it("remembers a stop that came before the microphone opened", () => {
    expect(run(start, { type: "stop" }).current).toEqual({ phase: "opening", threadId: "t", stopWhenOpen: true });
  });

  it("can be cancelled in every phase", () => {
    expect(run(start, { type: "cancel" })).toEqual(VOICE_IDLE);
    expect(run(start, opened, { type: "cancel" })).toEqual(VOICE_IDLE);
    expect(run(start, opened, { type: "stop" }, { type: "cancel" })).toEqual(VOICE_IDLE);
  });

  it("keeps a failure with its thread until it is tried again, dismissed or recorded over", () => {
    const failed = run(start, opened, { type: "stop" }, broke);
    expect(failed.current).toEqual({ phase: "idle" });
    expect(failed.failures).toEqual({ t: { message: "Model could not start", kept: true, local: true } });
    const elsewhere = nextVoiceState(failed, { type: "start", threadId: "u" });
    expect(elsewhere.failures).toBe(failed.failures);
    expect(nextVoiceState(elsewhere, { type: "retry", threadId: "t" })).toBe(elsewhere);
    expect(nextVoiceState(failed, start).failures).toEqual({});
    expect(nextVoiceState(failed, { type: "dismiss", threadId: "t" })).toEqual(VOICE_IDLE);
    expect(nextVoiceState(failed, { type: "retry", threadId: "t" })).toEqual({
      current: { phase: "transcribing", threadId: "t" },
      failures: {},
    });
  });

  it("does not try again what was not kept", () => {
    const failed = run(start, { ...broke, kept: false });
    expect(nextVoiceState(failed, { type: "retry", threadId: "t" })).toBe(failed);
  });

  it("ignores what does not fit", () => {
    expect(run({ type: "stop" })).toBe(VOICE_IDLE);
    expect(run(broke)).toBe(VOICE_IDLE);
    const recording = run(start, opened);
    expect(nextVoiceState(recording, { type: "start", threadId: "u" })).toBe(recording);
    expect(nextVoiceState(recording, { type: "transcribed" })).toBe(recording);
  });
});

describe("microphoneError", () => {
  it("says what happened in a few words", () => {
    expect(microphoneError(new DOMException("x", "NotAllowedError"))).toBe("Microphone access was refused.");
    expect(microphoneError({ name: "NotFoundError" })).toBe("No microphone was found.");
    expect(microphoneError(new Error("odd"))).toBe("The microphone could not be used.");
    expect(microphoneError(null)).toBe("The microphone could not be used.");
  });
});

describe("formatVoiceElapsed", () => {
  it("counts minutes and seconds", () => {
    expect(formatVoiceElapsed(0)).toBe("0:00");
    expect(formatVoiceElapsed(7_900)).toBe("0:07");
    expect(formatVoiceElapsed(150_000)).toBe("2:30");
  });
});

describe("voiceClock", () => {
  it("counts down for the last half a minute", () => {
    expect(voiceClock(7_900)).toEqual({ label: "0:07", ending: false });
    expect(voiceClock(149_000)).toEqual({ label: "2:29", ending: false });
    expect(voiceClock(150_000)).toEqual({ label: "0:30 left", ending: true });
    expect(voiceClock(179_200)).toEqual({ label: "0:01 left", ending: true });
    expect(voiceClock(181_000)).toEqual({ label: "0:00 left", ending: true });
  });
});

describe("live text", () => {
  it("is words, first the settled and then the draft", () => {
    expect(liveWords({ committed: "add a ", draft: " wave" })).toEqual([
      { text: "add", draft: false },
      { text: "a", draft: false },
      { text: "wave", draft: true },
    ]);
    expect(liveWords({ committed: "", draft: " " })).toEqual([]);
  });

  it("stands at the caret as the finished text will", () => {
    const live = { committed: "look at", draft: "this" };
    expect(aroundSpeech("please now", 6, 6, live)).toEqual({ before: "please ", after: " now" });
    expect(aroundSpeech("", 0, 0, live)).toEqual({ before: "", after: "" });
    expect(aroundSpeech("run the old tests", 8, 11, live)).toEqual({ before: "run the ", after: " tests" });
    expect(aroundSpeech("as it is", 2, 2, { committed: "", draft: "" })).toEqual({ before: "as it is", after: "" });
  });
});

describe("loudness", () => {
  const tone = (level: number) => Int16Array.from({ length: 800 }, (_, index) => Math.sin(index / 5) * level * 32767);

  it("goes from silence to a loud voice", () => {
    expect(loudness(new Int16Array(800))).toBe(0);
    expect(loudness(new Int16Array(0))).toBe(0);
    const [quiet, voice, loud] = [loudness(tone(0.01)), loudness(tone(0.1)), loudness(tone(1))];
    expect(quiet).toBeGreaterThan(0);
    expect(voice).toBeGreaterThan(quiet!);
    expect(loud).toBe(1);
  });
});

describe("microphoneSilent", () => {
  it("asks early when nothing was ever heard, and later after a pause", () => {
    expect(microphoneSilent(1_000, null, 4_000)).toBe(false);
    expect(microphoneSilent(1_000, null, 5_000)).toBe(true);
    expect(microphoneSilent(1_000, 3_000, 9_000)).toBe(false);
    expect(microphoneSilent(1_000, 3_000, 13_000)).toBe(true);
  });
});
