// What the preload script puts on `window.qccElectron`. Types only: a sandboxed preload
// cannot load modules of its own, and the frontend imports this too.

export type CommandError = { code: number; message: string; data?: unknown } | string;

/** Errors travel as values: one thrown across the context bridge keeps only its message. */
export type Reply = { ok: true; value: unknown } | { ok: false; error: CommandError };

export type EventName = "daemon-state" | "daemon-notification" | "notification-clicked";

export type ElectronBridge = {
  invoke(command: string, args: Record<string, unknown>): Promise<Reply>;
  /** Returns a function that stops the listening. */
  on(event: EventName, handler: (payload: unknown) => void): () => void;
  /** Where a dropped file is on disk; empty for one that is not. */
  pathForFile(file: File): string;
};
