// The connection to qccd, a port of `keep_connected` in src-tauri/src/main.rs with one
// difference: this shell never starts, stops or updates a daemon.

import { createConnection, type Socket } from "node:net";
import { homedir } from "node:os";
import { join } from "node:path";

/**
 * The first is `PROTOCOL_VERSION` of this tree (a test holds them equal). The rest are older
 * ones this frontend also works with: 37 only added to 36 (stopping one task, live output),
 * all of it absent from what a 36 daemon sends, so the app never asks it for any of that.
 */
export const PROTOCOLS: readonly number[] = [37, 36];

const NOT_CONNECTED = -1;
const RETRY_MS = 500;
const MISMATCH_RETRY_MS = 3000;

export type DaemonState =
  | { status: "connecting" }
  | { status: "connected"; socket: string }
  | { status: "disconnected"; error: string };

export type Failure = { code: number; message: string; data?: unknown };

/** As `paths::default_socket` in qcc-protocol. */
export function defaultSocket(env: NodeJS.ProcessEnv, home = homedir()): string {
  if (env.QCC_SOCKET) return env.QCC_SOCKET;
  if (env.XDG_RUNTIME_DIR) return join(env.XDG_RUNTIME_DIR, "qcc/qccd.sock");
  const data = env.QCC_DATA_DIR || (env.XDG_DATA_HOME ? join(env.XDG_DATA_HOME, "qcc") : join(home, ".local/share/qcc"));
  return join(data, "qccd.sock");
}

type Pending = { resolve: (value: unknown) => void; reject: (error: Failure) => void };

const lost: Failure = { code: NOT_CONNECTED, message: "the connection to qccd was lost" };

/** One socket: newline-delimited JSON-RPC. */
class Connection {
  private readonly pending = new Map<number, Pending>();
  private nextId = 1;
  private parts: string[] = [];

  constructor(
    private readonly socket: Socket,
    private readonly notify: (notification: { method: string; params: unknown }) => void,
  ) {
    socket.setEncoding("utf8");
    socket.on("data", (chunk: string) => this.read(chunk));
    socket.on("close", () => {
      for (const { reject } of this.pending.values()) reject(lost);
      this.pending.clear();
    });
  }

  call(method: string, params: unknown): Promise<unknown> {
    if (this.socket.destroyed) return Promise.reject(lost);
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  }

  close(): void {
    this.socket.destroy();
  }

  private read(chunk: string): void {
    // Joined only at a newline: a long timeline is one line of megabytes.
    let start = 0;
    for (let end = chunk.indexOf("\n"); end >= 0; end = chunk.indexOf("\n", start)) {
      this.parts.push(chunk.slice(start, end));
      const line = this.parts.join("");
      this.parts = [];
      start = end + 1;
      this.receive(line);
    }
    if (start < chunk.length) this.parts.push(chunk.slice(start));
  }

  private receive(line: string): void {
    let message: { id?: number; method?: string; params?: unknown; result?: unknown; error?: Failure };
    try {
      message = JSON.parse(line) as typeof message;
    } catch {
      return;
    }
    if (typeof message.method === "string") {
      this.notify({ method: message.method, params: message.params ?? null });
      return;
    }
    const waiting = message.id === undefined ? undefined : this.pending.get(message.id);
    if (!waiting) return;
    this.pending.delete(message.id!);
    if (message.error) waiting.reject(message.error);
    else waiting.resolve(message.result ?? null);
  }
}

export class Daemon {
  state: DaemonState = { status: "connecting" };
  private connection: Connection | null = null;
  private timer: NodeJS.Timeout | null = null;
  private attempt: Socket | null = null;
  private stopped = false;

  constructor(
    readonly socket: string,
    private readonly events: {
      state: (state: DaemonState) => void;
      notification: (notification: { method: string; params: unknown }) => void;
    },
    private readonly retryMs = RETRY_MS,
  ) {}

  start(): void {
    this.connect();
  }

  stop(): void {
    this.stopped = true;
    if (this.timer) clearTimeout(this.timer);
    this.attempt?.destroy();
  }

  call(method: string, params: unknown): Promise<unknown> {
    if (!this.connection) return Promise.reject({ code: NOT_CONNECTED, message: "not connected to qccd" });
    return this.connection.call(method, params);
  }

  private set(state: DaemonState): void {
    if (JSON.stringify(state) === JSON.stringify(this.state)) return;
    this.state = state;
    this.events.state(state);
  }

  private retry(error: string, after = this.retryMs): void {
    this.connection = null;
    if (this.stopped) return;
    this.set({ status: "disconnected", error });
    this.timer = setTimeout(() => this.connect(), after);
  }

  private connect(): void {
    const socket = createConnection(this.socket);
    this.attempt = socket;
    let failure = "the connection to qccd was lost";
    let after = this.retryMs;
    socket.on("error", (error) => {
      failure = `cannot connect to qccd at ${this.socket}: ${error.message}`;
    });
    socket.on("close", () => this.retry(failure, after));
    socket.once("connect", () => {
      const connection = new Connection(socket, (notification) => this.events.notification(notification));
      void this.mismatch(connection).then((mismatch) => {
        if (socket.destroyed) return;
        if (mismatch) {
          failure = mismatch;
          after = Math.max(MISMATCH_RETRY_MS, this.retryMs);
          connection.close();
          return;
        }
        this.connection = connection;
        this.set({ status: "connected", socket: this.socket });
      });
    });
  }

  private async mismatch(connection: Connection): Promise<string | null> {
    let status: { protocol: number; pid: number; version: string };
    try {
      status = (await connection.call("daemon.status", {})) as typeof status;
    } catch (error) {
      return `qccd did not say which version it is: ${(error as Failure).message}`;
    }
    if (PROTOCOLS.includes(status.protocol)) return null;
    return `the running qccd (pid ${status.pid}, version ${status.version}) speaks protocol ${status.protocol}, this window needs ${PROTOCOLS.join(" or ")}`;
  }
}
