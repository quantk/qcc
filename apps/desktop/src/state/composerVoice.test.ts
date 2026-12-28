// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import type { Api } from "../api/api";
import type { Thread, VoiceLiveStage, VoiceStatusResult } from "../api/protocol.gen";
import { Composer } from "../modules/timeline/Composer";
import { voiceRecorder } from "../modules/voice-input/recorder";
import { refreshVoiceStatus } from "../modules/voice-input/status";
import { AppStore, provideStore } from "./store";
import { emptyTimeline } from "./timeline";

const microphone = vi.hoisted(() => ({ sound: (_pcm: Int16Array) => {}, closed: false }));

vi.mock("../modules/voice-input/capture", () => ({
  recorderSupport: () => ({ microphone: true }),
  listMicrophones: () => Promise.resolve({ all: [], system: null }),
  onMicrophonesChanged: () => () => {},
  Capture: {
    open: (_wanted: unknown, events: { onSound: (pcm: Int16Array) => void }) => {
      microphone.sound = events.onSound;
      microphone.closed = false;
      const close = () => void (microphone.closed = true);
      return Promise.resolve({ close, finish: () => Promise.resolve(null).finally(close) });
    },
  },
}));

const status: VoiceStatusResult = {
  recognizers: [
    { plugin: "p", id: "here", name: "GigaAM v4", description: "", local: true, live: true, size: null, state: { kind: "ready" } },
  ],
  chosen: { plugin: "p", recognizer: "here" },
  reason: null,
};

let unmount: (() => void) | null = null;

beforeAll(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const none = { matches: false, addEventListener: () => {}, removeEventListener: () => {} };
  vi.stubGlobal("matchMedia", (media: string) => ({ ...none, media }));
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
});

afterEach(() => {
  act(() => voiceRecorder.cancel());
  unmount?.();
  unmount = null;
});

/** A thread whose composer has `draft`, with a recording under way. `finish` answers for its text. */
async function speaking(draft: string, finish: () => Promise<{ text: string }>) {
  const calls: { method: string; params: unknown }[] = [];
  const listeners = new Set<(notification: unknown) => void>();
  const answers: Record<string, () => Promise<unknown>> = {
    "voice.status": () => Promise.resolve(status),
    "voice.open": () => Promise.resolve({ recording: 7 }),
    "voice.audio": () => Promise.resolve({}),
    "voice.finish": finish,
  };
  const api = {
    call: (method: string, params: unknown) => {
      calls.push({ method, params });
      return answers[method]?.() ?? new Promise(() => {});
    },
    onNotification: (listener: (notification: unknown) => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as Api;
  provideStore(new AppStore(api, (run) => run()));
  const thread = { id: `thr_voice_${Math.random()}`, provider: "echo", status: "idle", cwd: "/w", created_at: 1 } as Thread;
  const box = document.createElement("div");
  document.body.append(box);
  const root = createRoot(box);
  const context = { thread, timeline: emptyTimeline, provider: undefined, parent: undefined, children: [] };
  unmount = () => {
    act(() => root.unmount());
    box.remove();
  };
  await act(async () => {
    refreshVoiceStatus(true);
    root.render(createElement(Composer, { thread, timeline: context.timeline, context }));
  });
  const field = box.querySelector("textarea")!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, draft);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await act(async () => voiceRecorder.start(thread.id));
  act(() => microphone.sound(new Int16Array(1600).fill(9000)));
  return {
    box,
    field,
    asked: (method: string) => calls.filter((call) => call.method === method),
    enter: () =>
      act(async () => void field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }))),
    hear: (committed: string, draft: string, stage: VoiceLiveStage) =>
      act(() => {
        const params = { recording: 7, committed, draft, stage };
        for (const listener of listeners) listener({ method: "voice.live", params });
      }),
  };
}

describe("a message that is being dictated", () => {
  it("gets the words with Enter and is not sent before the next Enter", async () => {
    const { field, asked, enter } = await speaking("Проверь", () => Promise.resolve({ text: "Сборку и тесты." }));
    await enter();
    expect(asked("voice.finish")).toHaveLength(1);
    expect(field.value).toBe("Проверь сборку и тесты.");
    expect(asked("thread.send")).toHaveLength(0);

    await enter();
    expect(asked("thread.send").map((call) => (call.params as { text: string }).text)).toEqual(["Проверь сборку и тесты."]);
  });

  it("tells at once that the recognizer broke off, and goes on being recorded", async () => {
    const failed = () => Promise.reject(new Error("GigaAM v4 stopped working"));
    const { box, field, asked, enter, hear } = await speaking("Проверь", failed);
    hear("", "Сборку", { kind: "hearing" });
    const live = () => box.querySelector("[data-slot=live-text]")?.textContent;
    expect(live()).toContain("Проверь сборку");

    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    hear("", "Сборку", { kind: "restarting" });
    expect(box.textContent).not.toContain("again");
    act(() => void vi.advanceTimersByTime(500));
    expect(box.textContent).toContain("GigaAM v4 broke off. Starting it again");
    hear("", "Сборку и тесты", { kind: "hearing" });
    expect(box.textContent).not.toContain("again");
    vi.useRealTimers();

    hear("", "Сборку и тесты", { kind: "stopped", reason: "GigaAM v4 stopped working" });
    expect(box.textContent).toContain("GigaAM v4 stopped working. Live text stopped here, but the recording goes on");
    expect(live()).toContain("Проверь сборку и тесты");
    expect(microphone.closed).toBe(false);
    const sent = asked("voice.audio").length;
    act(() => microphone.sound(new Int16Array(1600).fill(9000)));
    expect(asked("voice.audio")).toHaveLength(sent + 1);

    await enter();
    expect(field.value).toBe("Проверь");
    expect(box.textContent).toContain("The recording is kept. It was not sent anywhere.");
    expect([...box.querySelectorAll("button")].map((button) => button.textContent)).toContain("Try again");
    expect(asked("voice.transcribe")).toHaveLength(0);
  });
});
