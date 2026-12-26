import { beforeEach, describe, expect, it, vi } from "vitest";

import { type Api, ApiError } from "../api/api";
import type { Project } from "../api/protocol.gen";
import { shownColor } from "./projectColor";
import { AppStore } from "./store";

const shop: Project = { id: "p", name: "Shop", folders: ["/shop"], created_at: 0, color: "teal" };

beforeEach(() => {
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
});

async function storeWithShop(update: (params: object) => Project) {
  const calls: string[] = [];
  const api: Api = {
    call: (async (method: string, params: object) => {
      calls.push(method);
      if (method === "project.create") return { project: shop };
      if (method === "project.update") return { project: update(params) };
      throw new Error(`unexpected ${method}`);
    }) as Api["call"],
    onNotification: () => () => {},
    onDaemonState: () => () => {},
    daemonState: () => new Promise(() => {}),
  };
  const store = new AppStore(api);
  await store.saveProject(null, shop.name, shop.folders, null, "teal");
  calls.length = 0;
  const shown = () => shownColor(store.getState().projects[0]!, store.getState().colorPreview);
  return { store, calls, shown };
}

describe("the preview of a project's color", () => {
  it("is shown instead of the saved color without touching the project or the daemon", async () => {
    const { store, calls, shown } = await storeWithShop(() => shop);
    expect(shown()).toBe("teal");
    store.previewColor("p", "pink");
    expect(shown()).toBe("pink");
    store.previewColor("p", null);
    expect(shown()).toBeNull();
    expect(store.getState().projects).toEqual([shop]);
    expect(calls).toEqual([]);
  });

  it("belongs to one project", () => {
    expect(shownColor(shop, { id: "other", color: "pink" })).toBe("teal");
  });

  it("gives the saved color back when dropped", async () => {
    const { store, shown } = await storeWithShop(() => shop);
    store.previewColor("p", null);
    store.dropColorPreview("other");
    expect(shown()).toBeNull();
    store.dropColorPreview("p");
    expect(shown()).toBe("teal");
  });

  it("keeps the picked color through a save", async () => {
    const { store, shown } = await storeWithShop((params) => ({ ...shop, ...params }));
    store.previewColor("p", "pink");
    await store.saveProject("p", shop.name, shop.folders, null, "pink");
    expect(shown()).toBe("pink");
    store.dropColorPreview("p");
    expect(shown()).toBe("pink");
  });

  it("stays when a save fails", async () => {
    const { store, shown } = await storeWithShop(() => {
      throw new ApiError(-32602, "no such folder");
    });
    store.previewColor("p", "pink");
    expect(await store.saveProject("p", shop.name, shop.folders, null, "pink")).toBeNull();
    expect(shown()).toBe("pink");
  });
});
