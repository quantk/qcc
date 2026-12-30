import { describe, expect, it, vi } from "vitest";

import type { Api } from "../api/api";
import type { Item } from "../api/protocol.gen";
import { AppStore } from "./store";
import { wholeOutput } from "./wholeOutputs";

const step = (extra: Partial<Item> = {}) => ({ id: "itm_1", type: "command", status: "completed", command: "make", output: "a\n…\nz", ...extra }) as Item;
const cut = step({ cut: { seq: 7, bytes: 9000, lines: 300 } });

function storeWith(answer: () => Promise<{ output: string }>) {
  const call = vi.fn((_method: string, _params: unknown) => answer());
  return { store: new AppStore({ call } as unknown as Api), call };
}

describe("reading the whole of a cut output", () => {
  it("asks once, however many want it, and never again", async () => {
    const { store, call } = storeWith(async () => ({ output: "all of it" }));
    const both = [store.readOutput("t", cut), store.readOutput("t", cut)];
    expect(store.getState().wholeOutputs).toEqual({ itm_1: { state: "loading" } });
    expect(wholeOutput(cut, store.getState().wholeOutputs)).toBeNull();
    expect(await Promise.all(both)).toEqual(["all of it", "all of it"]);
    expect(await store.readOutput("t", cut)).toBe("all of it");
    expect(wholeOutput(cut, store.getState().wholeOutputs)).toBe("all of it");
    expect(call.mock.calls).toEqual([["thread.item_output", { thread_id: "t", item_id: "itm_1", seq: 7 }]]);
  });

  it("says why it failed and can be tried again", async () => {
    let failing = true;
    const { store, call } = storeWith(async () => {
      if (failing) throw new Error("the daemon is gone");
      return { output: "all of it" };
    });
    expect(await store.readOutput("t", cut)).toBeNull();
    expect(store.getState().wholeOutputs).toEqual({ itm_1: { state: "failed", error: "the daemon is gone" } });
    failing = false;
    expect(await store.readOutput("t", cut)).toBe("all of it");
    expect(call).toHaveBeenCalledTimes(2);
  });

  it("asks for nothing when the output came whole", async () => {
    const { store, call } = storeWith(async () => ({ output: "?" }));
    expect(await store.readOutput("t", step())).toBe("a\n…\nz");
    expect(await store.readOutput("t", step({ output: null } as Partial<Item>))).toBe("");
    expect(call).not.toHaveBeenCalled();
  });
});
