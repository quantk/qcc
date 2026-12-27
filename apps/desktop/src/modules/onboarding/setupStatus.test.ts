import { describe, expect, it, vi } from "vitest";

import { type Api, type DaemonState } from "../../api/api";
import type { SetupStatus } from "../../api/protocol.gen";
import { AppStore } from "../../state/store";
import { showWhenDue } from "./setupStatus";

function fakeStore(status: SetupStatus) {
  let state: (state: DaemonState) => void = () => {};
  const asked: string[] = [];
  const api: Api = {
    call: ((method: string) => {
      asked.push(method);
      // Everything else the store asks on connecting stays unanswered.
      return method === "setup.status" ? Promise.resolve(status) : new Promise(() => {});
    }) as Api["call"],
    onNotification: () => () => {},
    onDaemonState: (handler) => {
      state = handler;
      return () => {};
    },
    daemonState: () => new Promise(() => {}),
  };
  const app = new AppStore(api, (run) => run());
  app.start();
  return {
    app,
    asked: () => asked.filter((method) => method === "setup.status").length,
    connect: () => state({ status: "connected", socket: "/tmp/qccd.sock" }),
    disconnect: () => state({ status: "disconnected", error: "gone" }),
  };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("the setup on a clean install", () => {
  it("is shown once, when the daemon says it is due", async () => {
    const daemon = fakeStore({ completed: false, pending: true });
    const show = vi.fn();
    showWhenDue(daemon.app, show);
    expect(daemon.asked()).toBe(0);
    daemon.connect();
    await settle();
    daemon.disconnect();
    daemon.connect();
    await settle();
    expect(show).toHaveBeenCalledTimes(1);
    expect(daemon.asked()).toBe(1);
  });

  it("is left alone for someone who has used qcc or skipped it", async () => {
    const daemon = fakeStore({ completed: false, pending: false });
    const show = vi.fn();
    showWhenDue(daemon.app, show);
    daemon.connect();
    await settle();
    expect(show).not.toHaveBeenCalled();
  });
});
