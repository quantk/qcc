// The one connection to qccd. A daemon that does not run is started; one that runs is never
// stopped from here, even of another version: it may be running agents.

import { createConnection, type Socket } from "node:net";

/** `PROTOCOL_VERSION` of this tree's qcc-protocol; a test holds them equal. */
export const PROTOCOL = 38;

const NOT_CONNECTED = -1;
const RETRY_MS = 500;
/** A daemon that keeps dying is not restarted in a tight loop. */
const LAUNCH_EVERY_MS = 15_000;
/** For how long a daemon just started is waited for before the window says it is not there. */
const STARTING_MS = 3000;
const MISMATCH_RETRY_MS = 3000;

export type DaemonState =
  | { status: "connecting" }
  | { status: "connected"; socket: string }
  | { status: "disconnected"; error: string };

export type Failure = { code: number; message: string; data?: unknown };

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
  private launchedAt = -Infinity;
  private launchFailure: string | null = null;

  constructor(
    readonly socket: string,
    private readonly launch: () => Promise<void>,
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

  private retry(state: DaemonState, after = this.retryMs): void {
    this.connection = null;
    if (this.stopped) return;
    this.set(state);
    this.timer = setTimeout(() => this.connect(), after);
  }

  private connect(): void {
    const socket = createConnection(this.socket);
    this.attempt = socket;
    let failure = "the connection to qccd was lost";
    let after = this.retryMs;
    /** Nothing answers at the socket. */
    let absent: string | null = null;
    let connected = false;
    socket.on("error", (error) => {
      if (!connected) absent = `cannot connect to qccd at ${this.socket}: ${error.message}`;
    });
    socket.on("close", () => {
      if (absent) void this.launchFor(absent).then((state) => this.retry(state));
      else this.retry({ status: "disconnected", error: failure }, after);
    });
    socket.once("connect", () => {
      connected = true;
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

  /** Starts the daemon nothing answered for, unless that was just done; what to show meanwhile. */
  private async launchFor(error: string): Promise<DaemonState> {
    if (this.stopped) return this.state;
    if (performance.now() - this.launchedAt >= LAUNCH_EVERY_MS) {
      this.launchedAt = performance.now();
      this.launchFailure = await this.launch().then(
        () => null,
        (failure: Error) => failure.message,
      );
    }
    if (this.launchFailure) return { status: "disconnected", error: `${error}; cannot start qccd: ${this.launchFailure}` };
    if (performance.now() - this.launchedAt < STARTING_MS) return { status: "connecting" };
    return { status: "disconnected", error };
  }

  private async mismatch(connection: Connection): Promise<string | null> {
    let status: { protocol: number; pid: number; version: string };
    try {
      status = (await connection.call("daemon.status", {})) as typeof status;
    } catch (error) {
      return `qccd did not say which version it is: ${(error as Failure).message}`;
    }
    if (status.protocol === PROTOCOL) return null;
    return (
      `the running qccd (pid ${status.pid}, version ${status.version}) speaks protocol ${status.protocol}, this app ` +
      `needs ${PROTOCOL}. Stop it (\`kill ${status.pid}\`; agents it runs are interrupted) and the app starts the new one`
    );
  }
}
