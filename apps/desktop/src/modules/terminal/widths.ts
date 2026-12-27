// The daemon's screen is Ghostty's, and a character it takes for two columns has to take two here:
// with other widths the cursor of a program would stand elsewhere than what it draws. The add-on
// finds which characters are one cluster; how wide it is, is Ghostty's table's to say.

import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import type { ITerminalAddon, IUnicodeVersionProvider, Terminal } from "@xterm/xterm";

import table from "./ghosttyWidths.json";

/** The last code point the table tells of: past it are private and unassigned ones, one column wide. */
const LAST = 0x323af;
const WIDTH = 0b11;
const EMOJI = 0b100;
const TONED = 0b1000;

const VS16 = 0xfe0f;

/** Width and flags of each code point, unpacked once. */
let properties: Uint8Array | null = null;

function unpacked(): Uint8Array {
  if (properties) return properties;
  const all = new Uint8Array(LAST + 1).fill(1);
  const mark = (runs: readonly number[][], change: (value: number) => number) => {
    for (const [first = 0, last = 0] of runs) for (let code = first; code <= last; code++) all[code] = change(all[code]!);
  };
  mark(table.zero, () => 0);
  mark(table.two, () => 2);
  mark(table.emoji, (value) => value | EMOJI);
  mark(table.toned, (value) => value | TONED);
  return (properties = all);
}

// What xterm.js keeps of a character for the next one: bit 0 joined, bits 1 and 2 the width, then
// the kind the add-on gave it, of which it reads four bits back. The flags stand above those.
const KIND = 0b1111000;
const FLAGS_AT = 16;

class GhosttyWidths implements IUnicodeVersionProvider {
  readonly version = "ghostty";
  private readonly properties = unpacked();

  constructor(private readonly graphemes: IUnicodeVersionProvider) {}

  private of(code: number): number {
    return code <= LAST ? this.properties[code]! : 1;
  }

  wcwidth(code: number): 0 | 1 | 2 {
    return (this.of(code) & WIDTH) as 0 | 1 | 2;
  }

  charProperties(code: number, preceding: number): number {
    if (code >= 0x20 && code < 0x7f && (preceding & KIND) === 0) return (1 << 1) | ((this.of(code) & ~WIDTH) << FLAGS_AT);
    const own = this.of(code);
    const width = own & WIDTH;
    const before = (preceding >> 1) & WIDTH;
    const flags = preceding >> FLAGS_AT;
    const found = this.graphemes.charProperties(code, preceding & (KIND | 0b111));
    let joined = (found & 1) === 1;
    if (joined && code >= 0x1f3fb && code <= 0x1f3ff && !(flags & TONED)) joined = false;
    let total = joined ? Math.min(2, before + width) : width;
    if (code === VS16 && flags & EMOJI) total = 2;
    if (width === 0 && !joined && before > 0) {
      joined = true;
      total = before;
    }
    return ((own & ~WIDTH) << FLAGS_AT) | (found & KIND) | (total << 1) | (joined ? 1 : 0);
  }
}

export class GhosttyWidthsAddon implements ITerminalAddon {
  activate(terminal: Terminal): void {
    let graphemes: IUnicodeVersionProvider | null = null;
    // The add-on has no other way to its provider.
    const unicode = {
      versions: [],
      activeVersion: "",
      register: (provider: IUnicodeVersionProvider) => {
        if (provider.version.endsWith("graphemes")) graphemes = provider;
      },
    };
    new UnicodeGraphemesAddon().activate({ unicode } as unknown as Terminal);
    if (!graphemes) throw new Error("the graphemes add-on gave no provider");
    terminal.unicode.register(new GhosttyWidths(graphemes));
    terminal.unicode.activeVersion = "ghostty";
  }

  dispose(): void {}
}
