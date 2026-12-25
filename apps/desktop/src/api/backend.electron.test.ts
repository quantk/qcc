import { describe, expect, it, vi } from "vitest";

import type { ElectronBridge, Reply } from "../../electron/bridge.cjs";
import { electronBackend } from "./backend.electron";

function bridge(reply: Reply): ElectronBridge & { invoke: ReturnType<typeof vi.fn> } {
  return { invoke: vi.fn(async () => reply), on: () => () => {}, pathForFile: () => "" };
}

describe("the Electron backend", () => {
  it("is absent without the bridge", () => {
    expect(electronBackend(undefined)).toBeNull();
  });

  it("unwraps what a command answers, and rejects with what it failed with", async () => {
    await expect(electronBackend(bridge({ ok: true, value: 7 }))!.invoke("x")).resolves.toBe(7);
    const error = { code: -32005, message: "busy" };
    await expect(electronBackend(bridge({ ok: false, error }))!.invoke("x")).rejects.toEqual(error);
  });

  it("asks for what Tauri does with a plugin through commands of its own", async () => {
    const spy = bridge({ ok: true, value: "/folder" });
    const backend = electronBackend(spy)!;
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
