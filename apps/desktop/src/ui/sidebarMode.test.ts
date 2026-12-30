import { beforeEach, describe, expect, it } from "vitest";

import type { Api, DaemonState } from "../api/api";
import type { Thread } from "../api/protocol.gen";
import { REVIEWS_VIEW } from "../state/startedReviews";
import { AppStore, provideStore } from "../state/store";
import { ui } from "./registry";
import { leaveReviews, sidebarModeNow } from "./sidebarMode";

function thread(id: string, extra: Partial<Thread> = {}): Thread {
  return { id, provider: "echo", cwd: "/work", title: id, status: "idle", created_at: 1, updated_at: 1, last_seq: 1, ...extra } as Thread;
}
const review = { plugin: "forge", id: "128", label: "!128", head: "h1" } as Thread["review"];

const LISTED = [
  thread("work"),
  thread("later"),
  thread("128", { review, last_turn_status: "completed", last_turn_at: 5 }),
  thread("q", { parent: "128", hidden: true, question: { head: "h1" }, last_turn_status: "completed", last_turn_at: 6 } as Partial<Thread>),
];

const ANSWERS: Record<string, unknown> = {
  "thread.watch": { threads: LISTED },
  "thread.list_archived": { revision: "r", threads: [] },
  "thread.events": { events: [] },
  "thread.unsubscribe": {},
  "plugin.list": { plugins: [] },
  "project.list": { projects: [] },
  "settings.get": { settings: {}, programs: [] },
  "agent.list": { agents: [] },
  "skill.list": { skills: [] },
  "automation.list": { automations: [] },
  "provider.limits": { limits: [], errors: [] },
  "secret.list": { backend: { kind: "file" }, secrets: [] },
  "mcp.status": { servers: {} },
  "desktop.get": { settings: {} },
  "desktop.set": { settings: {} },
  "desktop.publish": {},
};

async function connected(): Promise<AppStore> {
  let daemon: (state: DaemonState) => void = () => {};
  const api: Api = {
    call: (async (method: string, params: { thread_id: string }) => {
      if (method !== "thread.archive") return ANSWERS[method];
      const { thread_id } = params;
      return {
        thread: { ...LISTED.find((each) => each.id === thread_id), archived: true, last_seq: 9 },
        archived: LISTED.filter((each) => each.parent === thread_id).map((each) => ({ ...each, archived: true, last_seq: 9 })),
      };
    }) as Api["call"],
    onNotification: () => () => {},
    onDaemonState: (handler) => {
      daemon = handler;
      return () => {};
    },
    daemonState: () => new Promise(() => {}),
  };
  const app = new AppStore(api, (run) => run());
  provideStore(app);
  app.start();
  daemon({ status: "connected" } as DaemonState);
  await new Promise((done) => setTimeout(done, 0));
  return app;
}

const render = () => null;
for (const [order, id] of ["metrics", REVIEWS_VIEW].entries()) {
  ui.block({ id, title: id, hint: "", scope: "app", placement: { slot: "views", order }, render });
}

let app: AppStore;
const place = () => {
  const { selected, view } = app.getState();
  return selected ?? view;
};

beforeEach(async () => {
  app = await connected();
});

describe("the reviews in the sidebar", () => {
  it("come with every way to them and go with every way out", () => {
    expect(sidebarModeNow()).toBe("threads");
    app.openView(REVIEWS_VIEW);
    expect(sidebarModeNow()).toBe("reviews");
    app.select("128");
    expect(sidebarModeNow()).toBe("reviews");
    app.select("work");
    expect(sidebarModeNow()).toBe("threads");
    app.navigate(-1);
    expect([place(), sidebarModeNow()]).toEqual(["128", "reviews"]);
    app.navigate(1);
    expect([place(), sidebarModeNow()]).toEqual(["work", "threads"]);
  });

  it("give way to the place the user was at before them", () => {
    app.select("work");
    app.select("later");
    app.openView(REVIEWS_VIEW);
    app.select("128");
    app.openView(REVIEWS_VIEW);
    leaveReviews();
    expect([place(), sidebarModeNow()]).toEqual(["later", "threads"]);
    // A step of its own: back is to the reviews.
    app.navigate(-1);
    expect(place()).toBe(REVIEWS_VIEW);
  });

  it("give way to the threads when nothing was open before them", () => {
    app.openView(REVIEWS_VIEW);
    leaveReviews();
    expect([place(), sidebarModeNow()]).toEqual([null, "threads"]);
  });

  it("do not lead back to a thread archived meanwhile", async () => {
    app.select("work");
    app.select("later");
    app.openView(REVIEWS_VIEW);
    await app.archive("later", false);
    leaveReviews();
    expect(place()).toBe("work");
  });

  it("find another screen when Reviews is the first", () => {
    app.setBlockLayout({ [REVIEWS_VIEW]: { slot: "views", order: -1 } });
    expect(sidebarModeNow()).toBe("reviews");
    leaveReviews();
    expect([place(), sidebarModeNow()]).toEqual(["metrics", "threads"]);
  });

  it("are listed with the threads once the button of their screen is hidden", () => {
    app.setBlockLayout({ [REVIEWS_VIEW]: { slot: null, order: 0 } });
    app.select("128");
    expect(sidebarModeNow()).toBe("all");
  });
});

describe("archiving", () => {
  it("the open review leads to the Reviews screen", async () => {
    app.select("work");
    app.select("128");
    await app.archive("128", false);
    expect([place(), sidebarModeNow()]).toEqual([REVIEWS_VIEW, "reviews"]);
  });

  it("from the list of a phone stays at the list", async () => {
    app.select("128");
    const { listAsked } = app.getState();
    await app.archive("128", false);
    expect(app.getState().listAsked).toBe(listAsked + 1);
  });

  it("another review, or a thread, leaves the user where they are", async () => {
    app.select("work");
    await app.archive("128", false);
    expect(place()).toBe("work");
    await app.archive("work", false);
    expect(place()).toBe("work");
  });
});

describe("the archived shown", () => {
  it("are chosen for the reviews and for the threads apart", () => {
    app.showAllArchived(true, true);
    expect(app.getState().archivedShown).toMatchObject({ all: false, allReviews: true });
    app.showAllArchived(true);
    app.showAllArchived(false, true);
    expect(app.getState().archivedShown).toMatchObject({ all: true, allReviews: false });
  });
});

describe("what was seen", () => {
  it("includes the answers under a review that is read, or marked so", () => {
    app.markUnread("128");
    expect(app.getState().seen.q).toBe(5);
    app.markRead("128");
    expect(app.getState().seen).toMatchObject({ "128": 5, q: 6 });
  });
});
