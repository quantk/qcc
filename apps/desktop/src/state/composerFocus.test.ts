// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import type { Api } from "../api/api";
import type { Thread } from "../api/protocol.gen";
import { Composer } from "../modules/timeline/Composer";
import { focusComposer, insertIntoComposer } from "./composerInput";
import { AppStore, provideStore } from "./store";
import { emptyTimeline } from "./timeline";

/** What the device's screen answers to; everything else does not match. */
let matching: string[] = [];
let unmount: (() => void) | null = null;

beforeAll(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: matching.includes(query),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  unmount?.();
  unmount = null;
  matching = [];
});

let opened = 0;

function openThread() {
  const thread = { id: `thr_${++opened}`, provider: "echo", status: "idle", cwd: "/w", created_at: 1 } as Thread;
  const api = { call: () => new Promise(() => {}) } as unknown as Api;
  provideStore(new AppStore(api, (run) => run()));
  const container = document.createElement("div");
  document.body.append(container);
  const root = createRoot(container);
  const context = { thread, timeline: emptyTimeline, provider: undefined, parent: undefined, children: [] };
  act(() => root.render(createElement(Composer, { thread, timeline: context.timeline, context })));
  unmount = () => {
    act(() => root.unmount());
    container.remove();
  };
  const field = container.querySelector("textarea")!;
  return { thread, field };
}

describe("the message box of a thread just opened", () => {
  it("takes the focus on a computer, in a narrow window too", () => {
    for (const screen of [[], ["(max-width: 719px)"]]) {
      matching = screen;
      const { field } = openThread();
      expect(document.activeElement).toBe(field);
      unmount?.();
    }
  });

  it("leaves a phone's keyboard down until the user asks to write", () => {
    matching = ["(pointer: coarse)", "(max-width: 719px)"];
    const { thread, field } = openThread();
    expect(document.activeElement).not.toBe(field);

    // Reply, and what else puts the caret there on purpose.
    act(() => void focusComposer(thread.id));
    expect(document.activeElement).toBe(field);

    act(() => field.blur());
    act(() => insertIntoComposer(thread.id, "dictated"));
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe("dictated");
  });
});
