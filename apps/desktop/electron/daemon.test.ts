import { readFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer, type Server, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { Daemon, type DaemonState, defaultSocket, PROTOCOLS } from "./daemon.cjs";

let dir: string;
let path: string;
let server: Server | null = null;
let daemon: Daemon | null = null;
const sockets = new Set<Socket>();

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "qcc-electron-"));
  path = join(dir, "qccd.sock");
});

afterEach(async () => {
  daemon?.stop();
  daemon = null;
  await close();
  await rm(dir, { recursive: true, force: true });
});

/** Answers `daemon.status`, echoes `echo`, refuses `fail` and never answers `hang`. */
function listen(protocol: number): Promise<void> {
  server = createServer((socket) => {
    sockets.add(socket);
    socket.setEncoding("utf8");
    let buffer = "";
    socket.on("data", (chunk) => {
      buffer += chunk;
      const lines = buffer.split("\n");
      buffer = lines.pop()!;
      for (const line of lines) {
        const { id, method, params } = JSON.parse(line) as { id: number; method: string; params: unknown };
        const say = (body: object) => `${JSON.stringify({ jsonrpc: "2.0", id, ...body })}\n`;
        if (method === "daemon.status") socket.write(say({ result: { protocol, pid: 1, version: "9.9.9" } }));
        if (method === "fail") socket.write(say({ error: { code: -32005, message: "busy" } }));
        if (method === "echo") {
          const event = `${JSON.stringify({ jsonrpc: "2.0", method: "thread.event", params: { n: 1 } })}\n`;
          const reply = event + say({ result: params });
          // Split in the middle of a line, as a long answer arrives.
          socket.write(reply.slice(0, 20));
          setTimeout(() => socket.write(reply.slice(20)), 5);
        }
      }
    });
  });
  return new Promise((resolve) => server!.listen(path, resolve));
}

async function close(): Promise<void> {
  for (const socket of sockets) socket.destroy();
  sockets.clear();
  const closing = server;
  server = null;
  if (closing) await new Promise((resolve) => closing.close(resolve));
}

function start(notifications: unknown[] = []): { states: DaemonState[] } {
  const states: DaemonState[] = [];
  daemon = new Daemon(path, { state: (s) => states.push(s), notification: (n) => notifications.push(n) }, 10);
  daemon.start();
  return { states };
}

const until = (test: () => boolean) => expect.poll(test, { timeout: 2000 }).toBe(true);

describe("the connection to qccd", () => {
  it("speaks the protocol of this tree first", () => {
    const source = readFileSync(new URL("../../../crates/qcc-protocol/src/lib.rs", import.meta.url), "utf8");
    expect(source).toContain(`PROTOCOL_VERSION: u32 = ${PROTOCOLS[0]};`);
  });

  it("passes calls, their failures and notifications through", async () => {
    await listen(PROTOCOLS[0]!);
    const notifications: unknown[] = [];
    start(notifications);
    await until(() => daemon!.state.status === "connected");
    await expect(daemon!.call("echo", { text: "привет" })).resolves.toEqual({ text: "привет" });
    expect(notifications).toEqual([{ method: "thread.event", params: { n: 1 } }]);
    await expect(daemon!.call("fail", {})).rejects.toEqual({ code: -32005, message: "busy" });
  });

  it("waits for a daemon, loses it and finds it again", async () => {
    const { states } = start();
    await until(() => daemon!.state.status === "disconnected");
    await expect(daemon!.call("echo", {})).rejects.toMatchObject({ code: -1 });
    await listen(PROTOCOLS[0]!);
    await until(() => daemon!.state.status === "connected");
    const hanging = daemon!.call("hang", {});
    const rejected = expect(hanging).rejects.toMatchObject({ code: -1 });
    await close();
    await rejected;
    await until(() => daemon!.state.status === "disconnected");
    await listen(PROTOCOLS[0]!);
    await until(() => daemon!.state.status === "connected");
    expect(states.filter((s) => s.status === "connected")).toHaveLength(2);
  });

  it("accepts the older protocol it also works with", async () => {
    await listen(36);
    start();
    await until(() => daemon!.state.status === "connected");
  });

  it("refuses a daemon of another protocol", async () => {
    await listen(35);
    start();
    await until(() => daemon!.state.status === "disconnected");
    expect(daemon!.state).toMatchObject({ error: expect.stringContaining("speaks protocol 35") });
  });

  it("looks for the socket where qccd does", () => {
    expect(defaultSocket({ QCC_SOCKET: "/s", XDG_RUNTIME_DIR: "/r" }, "/h")).toBe("/s");
    expect(defaultSocket({ XDG_RUNTIME_DIR: "/r" }, "/h")).toBe("/r/qcc/qccd.sock");
    expect(defaultSocket({ XDG_DATA_HOME: "/d" }, "/h")).toBe("/d/qcc/qccd.sock");
    expect(defaultSocket({}, "/h")).toBe("/h/.local/share/qcc/qccd.sock");
  });
});
