// The daemon's API from a browser: a WebSocket to the remote gateway of qccd, which
// passes JSON-RPC through like the desktop backend does. The device's token comes from
// the pairing link (`#pair=<token>`) and is kept in local storage, never in a cookie.

import { type Api, ApiError, type DaemonState, type Notification, codes } from "./api";
import type { Methods } from "./protocol.gen";
import { readText, saveText } from "../util/storage";

const TOKEN_KEY = "qcc.remote-token";
const PAIR_PREFIX = "#pair=";
/** Close codes of the gateway (`crates/qcc-daemon/src/remote/gateway.rs`). */
const CLOSE_UNAUTHORIZED = 4401;
const CLOSE_TOO_MANY = 4429;
const RETRY_MIN_MS = 500;
const RETRY_MAX_MS = 10_000;
const RETRY_LIMITED_MS = 60_000;

export const NOT_PAIRED =
  "this browser is not paired: run `qcc remote pair` on the computer and open its link here";

/** The token in a pairing link, or a bare token as pasted. */
export function tokenFrom(text: string): string | null {
  const trimmed = text.trim();
  const at = trimmed.indexOf(PAIR_PREFIX);
  const token = at >= 0 ? trimmed.slice(at + PAIR_PREFIX.length) : trimmed;
  return /^[A-Za-z0-9_-]{20,}$/.test(token) ? token : null;
}

/** Takes the token out of the address bar, so it is neither bookmarked nor shared. */
function takeTokenFromLocation(): string | null {
  if (!location.hash.startsWith(PAIR_PREFIX)) return null;
  const token = tokenFrom(location.hash);
  history.replaceState(null, "", location.pathname + location.search);
  return token;
}

type Pending = { resolve: (value: unknown) => void; reject: (error: ApiError) => void };

export class WebSocketApi implements Api {
  private socket: WebSocket | null = null;
  private state: DaemonState = { status: "connecting" };
  private readonly stateHandlers = new Set<(state: DaemonState) => void>();
  private readonly notificationHandlers = new Set<(notification: Notification) => void>();
  private readonly pending = new Map<number, Pending>();
  private nextId = 1;
  private retryMs = RETRY_MIN_MS;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private token: string | null;

  constructor(private readonly url: string) {
    const fromLink = takeTokenFromLocation();
    if (fromLink) saveText(TOKEN_KEY, fromLink);
    this.token = fromLink ?? (readText(TOKEN_KEY) || null);
    // A phone suspends a page in the background and its socket with it.
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible" && this.state.status === "disconnected") this.reconnectNow();
    });
    this.connect();
  }

  get paired(): boolean {
    return this.token !== null;
  }

  get connected(): boolean {
    return this.state.status === "connected";
  }

  /** For the service worker, which cannot read local storage. */
  get deviceToken(): string | null {
    return this.token;
  }

  /** False when the text holds no token. */
  pair(text: string): boolean {
    const token = tokenFrom(text);
    if (!token) return false;
    this.token = token;
    saveText(TOKEN_KEY, token);
    this.reconnectNow();
    return true;
  }

  forget(): void {
    this.token = null;
    saveText(TOKEN_KEY, "");
    this.socket?.close();
  }

  async call<M extends keyof Methods>(method: M, params: Methods[M]["params"]): Promise<Methods[M]["result"]> {
    const socket = this.socket;
    if (!socket || this.state.status !== "connected") throw new ApiError(codes.notConnected, "not connected to qccd");
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
      socket.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }

  onNotification(handler: (notification: Notification) => void): () => void {
    this.notificationHandlers.add(handler);
    return () => this.notificationHandlers.delete(handler);
  }

  onDaemonState(handler: (state: DaemonState) => void): () => void {
    this.stateHandlers.add(handler);
    return () => this.stateHandlers.delete(handler);
  }

  daemonState(): Promise<DaemonState> {
    return Promise.resolve(this.state);
  }

  private setState(state: DaemonState) {
    if (JSON.stringify(state) === JSON.stringify(this.state)) return;
    this.state = state;
    for (const handler of [...this.stateHandlers]) handler(state);
  }

  private reconnectNow() {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    this.retryMs = RETRY_MIN_MS;
    if (this.socket) this.socket.close();
    else this.connect();
  }

  private connect() {
    const token = this.token;
    if (!token) {
      this.setState({ status: "disconnected", error: NOT_PAIRED });
      return;
    }
    if (this.state.status !== "disconnected") this.setState({ status: "connecting" });
    const socket = new WebSocket(this.url);
    this.socket = socket;
    let welcomed = false;
    socket.onopen = () => socket.send(JSON.stringify({ auth: token }));
    socket.onmessage = (event: MessageEvent<string>) => {
      let message: Record<string, unknown>;
      try {
        message = JSON.parse(event.data) as Record<string, unknown>;
      } catch {
        return;
      }
      if (!welcomed) {
        welcomed = message.auth === "ok";
        if (welcomed) {
          this.retryMs = RETRY_MIN_MS;
          this.setState({ status: "connected", socket: this.url });
        }
        return;
      }
      this.received(message);
    };
    socket.onclose = (event) => {
      if (this.socket === socket) this.socket = null;
      for (const { reject } of this.pending.values()) reject(new ApiError(codes.notConnected, "the connection to qccd was lost"));
      this.pending.clear();
      let wait = this.retryMs;
      this.retryMs = Math.min(this.retryMs * 2, RETRY_MAX_MS);
      if (event.code === CLOSE_UNAUTHORIZED) {
        // Revoked, or a token from before: only pairing again helps.
        this.token = null;
        saveText(TOKEN_KEY, "");
        this.setState({ status: "disconnected", error: `${NOT_PAIRED} (the daemon refused this browser's token)` });
        return;
      }
      if (event.code === CLOSE_TOO_MANY) wait = RETRY_LIMITED_MS;
      const reason = event.reason || (welcomed ? "the connection to qccd was lost" : "cannot reach qccd");
      this.setState({ status: "disconnected", error: reason });
      this.retryTimer = setTimeout(() => {
        this.retryTimer = null;
        this.connect();
      }, wait);
    };
  }

  private received(message: Record<string, unknown>) {
    if (typeof message.method === "string") {
      if (message.id === undefined) {
        const notification = { method: message.method, params: message.params } as Notification;
        for (const handler of [...this.notificationHandlers]) handler(notification);
      }
      return;
    }
    const id = typeof message.id === "number" ? message.id : null;
    const pending = id === null ? undefined : this.pending.get(id);
    if (!pending || id === null) return;
    this.pending.delete(id);
    const error = message.error as { code?: number; message?: string } | undefined;
    if (error) pending.reject(new ApiError(typeof error.code === "number" ? error.code : 0, String(error.message)));
    else pending.resolve(message.result);
  }
}

/** The gateway that served this page. */
export function webSocketUrl(): string {
  const scheme = location.protocol === "https:" ? "wss:" : "ws:";
  return `${scheme}//${location.host}/ws`;
}
