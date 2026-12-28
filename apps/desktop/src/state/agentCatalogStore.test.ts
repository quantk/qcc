import { describe, expect, it } from "vitest";

import type { Api } from "../api/api";
import { AppStore } from "./store";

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
    const store = new AppStore(api);
    const provider = { id: "echo", name: "Echo", capabilities: { list_skills: true, list_commands: true } };
    store["set"]({ allPlugins: [{ id: "echo", providers: [provider] }] as never });

    const first = await store.agentCatalogs.get("echo", "t");
    expect(first.skills).toHaveLength(1);
    expect(first.commands).toEqual([]);
    failing = false;
    await store.agentCatalogs.get("echo", "t");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect((await store.agentCatalogs.get("echo", "t")).commands).toHaveLength(1);
  });
});
