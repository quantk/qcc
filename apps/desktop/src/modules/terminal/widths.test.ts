import { Terminal } from "@xterm/headless";
import { expect, test } from "vitest";

import fixture from "./ghostty.fixture.json";
import { GhosttyWidthsAddon } from "./widths";

const [cols, rows] = fixture.size as [number, number];

function terminal() {
  const made = new Terminal({ cols, rows, allowProposedApi: true, scrollback: 1000 });
  made.loadAddon(new GhosttyWidthsAddon());
  return made;
}

const write = (to: Terminal, text: string) => new Promise<void>((done) => to.write(text, done));

/** Where the cursor stands after each of the texts, written alone at the start of a line. */
async function measured(texts: readonly string[]): Promise<number[]> {
  const to = terminal();
  const widths: number[] = [];
  to.parser.registerOscHandler(7777, () => {
    widths.push(to.buffer.active.cursorX);
    return true;
  });
  await write(to, texts.map((text) => `\x1b[H\x1b[2J${text}\x1b]7777;\x07`).join(""));
  return widths;
}

const parsed = (runs: string) =>
  runs.split(" ").flatMap((run) => {
    const [, first = "", last = "", width] = /^(\w+)-(\w+):(\d)$/.exec(run) ?? [];
    const from = parseInt(first, 16);
    return Array.from({ length: parseInt(last, 16) - from + 1 }, (_, at) => ({ code: from + at, width: Number(width) }));
  });

// xterm.js draws no soft hyphen, whatever its width, and cannot make narrower what it has drawn.
const SOFT_HYPHEN = 0xad;
const NARROWED = "⌚\ufe0e";
// After an emoji and a joiner, © and ® are a part of it by the letter of Unicode and not in Ghostty.
const SIGNS = [0xa9, 0xae];

test.each([
  ["afterLetter", (char: string) => `a${char}`],
  ["afterEmoji", (char: string) => `👩${char}`],
  ["afterJoiner", (char: string) => `👩\u200d${char}`],
  ["beforeLetter", (char: string) => `a${char}a`],
] as const)("every character takes as many columns as in Ghostty, %s", async (name, text) => {
  const all = parsed(fixture[name]);
  expect(all.length).toBeGreaterThan(200_000);
  const widths = await measured(all.map(({ code }) => text(String.fromCodePoint(code))));
  const known = name === "afterJoiner" ? [SOFT_HYPHEN, ...SIGNS] : [SOFT_HYPHEN];
  const wrong = all.flatMap(({ code, width }, at) => (widths[at] === width || known.includes(code) ? [] : [`${code.toString(16)}: ${widths[at]}, not ${width}`]));
  expect(wrong).toEqual([]);
});

test("clusters are as wide as in Ghostty", async () => {
  const clusters = fixture.clusters.filter(([text]) => text !== NARROWED);
  const widths = await measured(clusters.map(([text]) => String(text)));
  expect(clusters.map(([text], at) => [text, widths[at]])).toEqual(clusters);
});
