// Brings a terminal of the daemon to an emulator in the window: a snapshot, then all that comes
// after it, each confirmed once it is drawn so that the daemon knows how far behind the window is.

import type { Terminal } from "@xterm/xterm";

import type { TerminalOutputNotification, TerminalResizedNotification, TerminalSnapshotNotification } from "../../api/protocol.gen";

/** The daemon waits for a confirmation only after many times that. */
const CONFIRM_BYTES = 32 << 10;

export function toBytes(base64: string): Uint8Array {
  const text = atob(base64);
  const bytes = new Uint8Array(text.length);
  for (let at = 0; at < text.length; at++) bytes[at] = text.charCodeAt(at);
  return bytes;
}

export function toBase64(bytes: Uint8Array): string {
  let text = "";
  for (let at = 0; at < bytes.length; at += 8192) text += String.fromCharCode(...bytes.subarray(at, at + 8192));
  return btoa(text);
}

type Emulator = Pick<Terminal, "write" | "reset" | "resize">;

export class TerminalStream {
  private confirmed = 0;
  /** What came after a reset or a change of size that waits for the writes before it. */
  private held: (() => void)[] | null = null;

  constructor(
    private readonly emulator: Emulator,
    private readonly confirm: (offset: number) => void,
  ) {}

  snapshot({ offset, cols, rows, data }: Pick<TerminalSnapshotNotification, "offset" | "cols" | "rows" | "data">): void {
    this.afterWrites(() => {
      this.emulator.reset();
      this.emulator.resize(cols, rows);
    });
    this.write(data, () => {
      this.confirmed = offset;
      this.confirm(offset);
    });
  }

  output({ offset, data }: Pick<TerminalOutputNotification, "offset" | "data">): void {
    this.write(data, () => {
      if (offset - this.confirmed < CONFIRM_BYTES) return;
      this.confirmed = offset;
      this.confirm(offset);
    });
  }

  resized({ cols, rows, cursor }: Pick<TerminalResizedNotification, "cols" | "rows" | "cursor">): void {
    this.afterWrites(() => {
      this.emulator.resize(cols, rows);
      if (cursor) this.emulator.write(`\x1b[${cursor[1] + 1};${cursor[0] + 1}H`);
    });
  }

  private write(data: string, drawn: () => void): void {
    this.inTurn(() => this.emulator.write(toBytes(data), drawn));
  }

  private inTurn(act: () => void): void {
    if (this.held) this.held.push(act);
    else act();
  }

  /** Writes are parsed later, and `resize` parses all there are at once: nothing may follow it there. */
  private afterWrites(act: () => void): void {
    this.inTurn(() => {
      this.held = [];
      this.emulator.write("", () => {
        act();
        const held = this.held ?? [];
        this.held = null;
        for (const later of held) this.inTurn(later);
      });
    });
  }
}
