import { afterEach, describe, expect, it, vi } from "vitest";

import type { Api } from "../api/api";
import { AppStore } from "./store";

afterEach(() => vi.useRealTimers());

describe("the store's skills and commands of a thread", () => {
  it("does not take a failed request for an empty list", async () => {
    let failing = true;
    const api = {
      call: async (method: string) => {
        if (method === "provider.skills") return { skills: [{ name: "tdd", description: "" }] };
        if (failing) throw new Error("the agent did not answer");
        return { commands: [{ name: "compact", description: "" }] };
      },
    } as unknown as Api;
    vi.useFakeTimers({ toFake: ["Date"] });
    const store = new AppStore(api);
    const provider = { id: "echo", name: "Echo", capabilities: { list_skills: true, list_commands: true } };
    store["set"]({ allPlugins: [{ id: "echo", providers: [provider] }] as never });

    const first = await store.agentCatalogs.get("echo", "t");
    expect(first.skills).toHaveLength(1);
    expect(first.commands).toEqual([]);
    failing = false;
    // A failed list is not asked for again at once.
    vi.advanceTimersByTime(5000);
    await store.agentCatalogs.get("echo", "t");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect((await store.agentCatalogs.get("echo", "t")).commands).toHaveLength(1);
  });
});
