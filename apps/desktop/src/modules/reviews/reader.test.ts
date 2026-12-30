// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { Api } from "../../api/api";
import type { PluginInfo, SecretInfo, Settings } from "../../api/protocol.gen";
import { AppStore, provideStore } from "../../state/store";
import { watchReviews } from "./reader";

const forge = (more: Partial<PluginInfo> = {}) =>
  ({
    id: "forge",
    enabled: true,
    providers: [],
    permissions: { secrets: ["FORGE_*", "SHARED_TOKEN"] },
    review_source: { name: "Forge" },
    ...more,
  }) as unknown as PluginInfo;

const secret = (name: string, updated_at = 1): SecretInfo => ({ name, scope: { kind: "global" }, created_at: 1, updated_at });

// jsdom draws nothing, so its page is never in sight.
Object.defineProperty(document, "visibilityState", { get: () => "visible" });

let app: AppStore;
let asked: boolean[];
let stop: () => void;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The `fresh` of every list asked for once `change` was told to the window. */
async function after(change: () => void): Promise<boolean[]> {
  asked = [];
  change();
  await settle();
  return asked;
}
// The daemon tells the whole of them each time, as new objects.
const settings = (value: Settings) => () => app["set"]({ settings: { settings: structuredClone(value), programs: [] } as never });
const secrets = (...list: SecretInfo[]) => () => app["set"]({ secrets: { backend: { kind: "file", detail: "" }, secrets: list } });

beforeEach(async () => {
  asked = [];
  app = new AppStore({
    call: async (method: string, params: { fresh?: boolean }) => {
      if (method === "review.list") asked.push(params.fresh === true);
      return { sources: [] };
    },
  } as unknown as Api, (notify) => notify());
  provideStore(app);
  app["set"]({ daemon: { status: "connected" } as never });
  settings({ plugins: { forge: { instances: "a" } } })();
  secrets(secret("FORGE_TOKEN"), secret("OTHER"))();
  app["set"]({ allPlugins: [forge(), forge({ id: "notes", review_source: null })] });
  stop = watchReviews();
  await settle();
});

afterEach(() => stop());

describe("when the list of reviews is read again", () => {
  it("is read once as the window starts, from what is known", () => {
    expect(asked).toEqual([false]);
  });

  it("is not for a setting that has nothing to do with reviews", async () => {
    const plugins = { forge: { instances: "a" } };
    expect(await after(settings({ plugins }))).toEqual([]);
    expect(await after(settings({ plugins, default_provider: "claude" }))).toEqual([]);
    expect(await after(settings({ plugins: { ...plugins, notes: { place: "b" } } }))).toEqual([]);
  });

  it("is when a plugin that lists reviews is set otherwise", async () => {
    expect(await after(settings({ plugins: { forge: { instances: "b" } } }))).toEqual([true]);
    expect(await after(settings({}))).toEqual([true]);
  });

  it("is for a secret such a plugin may read, new, replaced or gone, and for no other", async () => {
    const [token, other] = [secret("FORGE_TOKEN"), secret("OTHER")];
    expect(await after(secrets(token, other))).toEqual([]);
    expect(await after(secrets(token, secret("OTHER", 2), secret("SHARED_TOKEN_2")))).toEqual([]);
    expect(await after(secrets(secret("FORGE_TOKEN", 2), other))).toEqual([true]);
    expect(await after(secrets(secret("FORGE_TOKEN", 2), secret("SHARED_TOKEN")))).toEqual([true]);
    expect(await after(secrets(secret("SHARED_TOKEN")))).toEqual([true]);
  });

  it("goes by what each plugin says of itself, whichever it is", async () => {
    const hub = forge({ id: "hub", permissions: { secrets: ["HUB_TOKEN"] } as never });
    expect(await after(() => app["set"]({ allPlugins: [forge(), hub] }))).toEqual([false]);
    expect(await after(secrets(secret("FORGE_TOKEN"), secret("HUB_TOKEN")))).toEqual([true]);
    expect(await after(settings({ plugins: { forge: { instances: "a" }, hub: { instances: "c" } } }))).toEqual([true]);
  });
});
