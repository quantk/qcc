import { describe, expect, it, vi } from "vitest";

import type { DesktopBridge, Reply } from "../../electron/bridge.cjs";
import { backendOver } from "./backend";

function bridge(reply: Reply): DesktopBridge & { invoke: ReturnType<typeof vi.fn> } {
  return { invoke: vi.fn(async () => reply), on: () => () => {}, pathForFile: () => "" };
}

describe("the app's backend", () => {
  it("is absent without the bridge", () => {
    expect(backendOver(undefined)).toBeNull();
  });

  it("unwraps what a command answers, and rejects with what it failed with", async () => {
    await expect(backendOver(bridge({ ok: true, value: 7 }))!.invoke("x")).resolves.toBe(7);
    const error = { code: -32005, message: "busy" };
    await expect(backendOver(bridge({ ok: false, error }))!.invoke("x")).rejects.toEqual(error);
  });

  it("asks for dialogs, links and the zoom through commands", async () => {
    const spy = bridge({ ok: true, value: "/folder" });
    const backend = backendOver(spy)!;
    await expect(backend.openDialog({ directory: true })).resolves.toBe("/folder");
    await backend.openUrl("https://example.com/");
    await backend.setZoom(1.2);
    expect(spy.invoke.mock.calls).toEqual([
      ["open_dialog", { options: { directory: true } }],
      ["open_url", { url: "https://example.com/" }],
      ["set_zoom", { factor: 1.2 }],
    ]);
  });
});
