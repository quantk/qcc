// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import { ThreadRef } from "../ui/kit/ThreadRef";
import { StatusDot } from "../ui/kit/StatusMark";
import { threadTone, threadToneLabel } from "./status";
import { type AppStore, provideStore } from "./store";

const ID = "thr_01a24b7a1111222233334444555566667";

beforeAll(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

function drawn(element: ReturnType<typeof createElement>): HTMLElement {
  const container = document.createElement("div");
  const root = createRoot(container);
  act(() => root.render(element));
  const copy = container.cloneNode(true) as HTMLElement;
  act(() => root.unmount());
  return copy;
}

describe("the chip of a thread named in a text", () => {
  const child = (patch: Partial<Thread>) =>
    ({ id: ID, title: "Docs", status: "idle", parent: "thr_parent", created_at: 1, ...patch }) as Thread;

  it.each([
    ["a result not opened yet", child({ last_turn_status: "completed", last_turn_at: 5 }), {}],
    ["a result already seen", child({ last_turn_status: "completed", last_turn_at: 5 }), { [ID]: 5 }],
    ["a thread at work", child({ status: "active" }), {}],
    ["an interrupted turn", child({ last_turn_status: "interrupted" }), {}],
    ["an archived thread", child({ archived: true, last_turn_status: "completed", last_turn_at: 5 }), {}],
  ])("has the dot and the words of the sidebar for %s", (_, thread, seen) => {
    const state = { threads: { [ID]: thread }, seen, selected: null };
    provideStore({ subscribe: () => () => {}, getState: () => state } as unknown as AppStore);

    const chip = drawn(createElement(ThreadRef, { id: ID, variant: "chip" }));
    const row = drawn(createElement(StatusDot, { tone: threadTone(thread, seen), title: threadToneLabel(thread, seen) }));
    const dot = chip.querySelector('[role="img"]');

    expect(dot?.getAttribute("title")).toBe(threadToneLabel(thread, seen));
    for (const name of row.firstElementChild!.classList) expect(dot?.classList).toContain(name);
    expect(chip.querySelector("a")?.getAttribute("title")).toBe(`Open Docs · ${threadToneLabel(thread, seen)}\n${ID}`);
  });
});
