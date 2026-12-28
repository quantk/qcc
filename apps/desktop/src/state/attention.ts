// Which thread the user has before them, for the daemon: it pushes nothing about that one to
// their devices.

import type { ThreadId } from "../api/protocol.gen";

/** A window left open and focused on an empty desk is looked at by nobody. */
export const AWAY_AFTER_MS = 2 * 60_000;

export type Watching = {
  /** The thread on screen, null while a list or a screen is there instead. */
  shown: ThreadId | null;
  focused: boolean;
};

export class Attention {
  private told: ThreadId | null = null;
  private lastInput: number;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly look: () => Watching,
    private readonly tell: (thread: ThreadId | null) => void,
  ) {
    this.lastInput = Date.now();
  }

  /** The user did something in the window, coming back to it included. */
  input = () => {
    this.lastInput = Date.now();
    // Input comes many times a second; only the first after a while away changes anything.
    if (this.told === null) this.check();
  };

  check = () => {
    const { shown, focused } = this.look();
    const left = this.lastInput + AWAY_AFTER_MS - Date.now();
    const thread = focused && left > 0 ? shown : null;
    if (this.timer) clearTimeout(this.timer);
    this.timer = thread === null ? null : setTimeout(this.check, left);
    if (thread === this.told) return;
    this.told = thread;
    this.tell(thread);
  };

  /** The daemon forgets with the connection what it was told on it. */
  reconnected = () => {
    this.told = null;
    this.check();
  };

  stop = () => {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
  };
}
