import { describe, expect, it } from "vitest";

import { type AgentCatalog, AgentCatalogs, type CatalogAnswer } from "./agentCatalog";

const catalog = (...skills: string[]): AgentCatalog => ({
  skills: skills.map((name) => ({ name, description: "" })),
  commands: [],
});

/** A fetch that answers from `answers`, and remembers how it was asked. */
function fake(answers: AgentCatalog[]) {
  const asked: boolean[] = [];
  const fetch = (_provider: string, _thread: string, refresh: boolean) => {
    asked.push(refresh);
    return Promise.resolve(answers[Math.min(asked.length - 1, answers.length - 1)]!);
  };
  return { asked, fetch };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("agent catalogs", () => {
  it("answers from what it knows and looks again in the background", async () => {
    const { asked, fetch } = fake([catalog("tdd"), catalog("tdd", "new")]);
    let now = 0;
    const catalogs = new AgentCatalogs(fetch, 3000, () => now);
    let heard = 0;
    catalogs.subscribe(() => heard++);

    expect((await catalogs.get("claude", "t")).skills.map((s) => s.name)).toEqual(["tdd"]);
    expect(asked).toEqual([false]);

    // A look right after the first is not worth running the agent again.
    catalogs.revalidate("claude", "t");
    expect(asked).toEqual([false]);

    now = 5000;
    catalogs.revalidate("claude", "t");
    catalogs.revalidate("claude", "t");
    expect(asked).toEqual([false, true]);
    // Still the old answer until the new one is in.
    await settle();
    expect(heard).toBe(1);
    expect((await catalogs.get("claude", "t")).skills.map((s) => s.name)).toEqual(["tdd", "new"]);
  });

  it("stays quiet when nothing changed and keeps threads apart", async () => {
    const { asked, fetch } = fake([catalog("tdd")]);
    let now = 0;
    const catalogs = new AgentCatalogs(fetch, 3000, () => now);
    let heard = 0;
    catalogs.subscribe(() => heard++);
    await catalogs.get("claude", "a");
    now = 10_000;
    catalogs.revalidate("claude", "a");
    await settle();
    expect(heard).toBe(0);
    // The first look at a thread shows what the daemon kept, then asks the agent.
    catalogs.revalidate("claude", "b");
    await settle();
    expect(asked).toEqual([false, true, false, true]);
  });

  it("waits for the first look only, not for a retry that hangs", async () => {
    let asked = 0;
    let now = 0;
    const catalogs = new AgentCatalogs(
      () => (++asked === 1 ? Promise.resolve({ skills: null, commands: null }) : new Promise<CatalogAnswer>(() => {})),
      3000,
      () => now,
    );
    const nothing = { skills: [], commands: [] };
    // Both of the composer's lists wait for the one first look.
    expect(await Promise.all([catalogs.get("claude", "t"), catalogs.get("claude", "t")])).toEqual([nothing, nothing]);
    expect(asked).toBe(1);

    for (now of [5000, 50_000]) {
      expect(await catalogs.get("claude", "t")).toEqual(nothing);
      expect(asked).toBe(2);
    }
  });

  it("asks for a failed list once in an interval, however often it is read", async () => {
    let asked = 0;
    let now = 0;
    const catalogs = new AgentCatalogs(
      () => {
        asked++;
        return Promise.reject(new Error("broken"));
      },
      3000,
      () => now,
    );
    const read = async () => {
      for (let times = 0; times < 3; times++) {
        expect(await catalogs.get("claude", "t")).toEqual({ skills: [], commands: [] });
        await settle();
      }
    };
    await read();
    expect(asked).toBe(1);
    now = 2999;
    await read();
    expect(asked).toBe(1);
    now = 3000;
    await read();
    expect(asked).toBe(2);
  });

  it("keeps a list it knew when looking again fails", async () => {
    const commands = [{ name: "compact", description: "" }];
    const answers: CatalogAnswer[] = [
      { skills: catalog("tdd").skills, commands: [] },
      { skills: null, commands },
      { skills: null, commands: null },
    ];
    let asked = 0;
    let now = 0;
    const catalogs = new AgentCatalogs(
      () => Promise.resolve(answers[asked++]!),
      3000,
      () => now,
    );
    let heard = 0;
    catalogs.subscribe(() => heard++);
    await catalogs.get("claude", "t");

    for (const at of [5000, 10_000]) {
      now = at;
      catalogs.revalidate("claude", "t");
      await settle();
    }
    expect(asked).toBe(3);
    expect(heard).toBe(1);
    expect(await catalogs.get("claude", "t")).toEqual({ skills: catalog("tdd").skills, commands });
  });

  it("asks again after a failure, and tells when that brought something", async () => {
    let fail = true;
    let now = 0;
    const catalogs = new AgentCatalogs(
      () => (fail ? Promise.reject(new Error("gone")) : Promise.resolve(catalog("x"))),
      3000,
      () => now,
    );
    let heard = 0;
    catalogs.subscribe(() => heard++);
    expect(await catalogs.get("claude", "t")).toEqual({ skills: [], commands: [] });
    expect(heard).toBe(0);

    fail = false;
    now = 5000;
    expect(await catalogs.get("claude", "t")).toEqual({ skills: [], commands: [] });
    await settle();
    expect(heard).toBe(1);
    expect((await catalogs.get("claude", "t")).skills).toHaveLength(1);
  });
});
