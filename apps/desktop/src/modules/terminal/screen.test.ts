import { Terminal } from "@xterm/headless";
import type { Terminal as WindowTerminal } from "@xterm/xterm";
import { describe, expect, test } from "vitest";

import fixture from "./ghostty.fixture.json";
import { onlyTyped } from "./silence";
import { TerminalStream, toBase64, toBytes } from "./stream";
import { GhosttyWidthsAddon } from "./widths";

const [cols, rows] = fixture.size as [number, number];

function terminal() {
  const made = new Terminal({ cols, rows, allowProposedApi: true, scrollback: 1000, reflowCursorLine: true });
  made.loadAddon(new GhosttyWidthsAddon());
  return made;
}

/** Once all that was sent is drawn; a change of size waits for a turn of its own. */
async function settled(to: Terminal) {
  for (let turn = 0; turn < 4; turn++) await new Promise<void>((done) => to.write("", done));
}
const encoded = (text: string) => toBase64(new TextEncoder().encode(text));

function shown(from: Terminal) {
  const { active } = from.buffer;
  return {
    size: [from.cols, from.rows],
    lines: Array.from({ length: from.rows }, (_, y) => active.getLine(active.baseY + y)?.translateToString(true).trimEnd()),
    // Past the last column xterm.js counts one more while the line is not wrapped yet.
    cursor: [Math.min(active.cursorX, from.cols - 1), active.cursorY],
  };
}

type Screen = (typeof fixture.screens)[number];
const expected = ({ size, screen, cursor }: Screen) => ({ size, lines: Array.from({ length: size[1]! }, (_, y) => screen[y] ?? ""), cursor });

describe.each(fixture.screens.map((screen) => [screen.name, screen] as const))("%s", (_, screen) => {
  test("is drawn from the stream as Ghostty has it", async () => {
    const made = terminal();
    const stream = new TerminalStream(made, () => {});
    stream.output({ offset: 0, data: encoded(screen.input) });
    if (screen.resized) stream.resized({ cols: screen.resized[0]!, rows: screen.resized[1]!, cursor: [screen.cursor[0]!, screen.cursor[1]!] });
    await settled(made);
    expect(shown(made)).toEqual(expected(screen));
  });

  test("is drawn from a snapshot, over what was there", async () => {
    const made = terminal();
    const stream = new TerminalStream(made, () => {});
    stream.output({ offset: 0, data: encoded("\x1b[?1049hold \x1b[31mthings\x1b[2;3r") });
    stream.snapshot({ offset: 0, cols: screen.size[0]!, rows: screen.size[1]!, data: encoded(screen.snapshot) });
    await settled(made);
    expect(shown(made)).toEqual(expected(screen));
  });
});

test("what follows a change of size is drawn at the new one", async () => {
  const made = terminal();
  const stream = new TerminalStream(made, () => {});
  stream.output({ offset: 0, data: encoded("before\r\n") });
  stream.resized({ cols: 10, rows });
  stream.output({ offset: 0, data: encoded("0123456789ab") });
  stream.resized({ cols: 30, rows, cursor: [12, 1] });
  stream.output({ offset: 0, data: encoded("c\r\n0123456789abcdef") });
  await settled(made);
  expect(shown(made).lines).toEqual(["before", "0123456789abc", "0123456789abcdef", "", "", ""]);
});

test("the shell is there when a full-screen program from a snapshot ends", async () => {
  const screen = fixture.screens.find(({ name }) => name === "a full-screen program")!;
  const made = terminal();
  const stream = new TerminalStream(made, () => {});
  stream.snapshot({ offset: 0, cols, rows, data: encoded(screen.snapshot) });
  await settled(made);
  expect(made.buffer.active.type).toBe("alternate");
  expect(made.modes).toMatchObject({ applicationCursorKeysMode: true, bracketedPasteMode: true });
  stream.output({ offset: 0, data: encoded("\x1b[?1049l") });
  await settled(made);
  expect(made.buffer.active.type).toBe("normal");
  const { lines } = shown(made);
  expect(lines.at(-1)).toBe("$ vim");
  expect(lines.at(-2)).toBe("line 11");
  expect(made.buffer.active.getLine(0)?.translateToString(true)).toBe("line 0");
});

test("what is drawn is confirmed: a snapshot at once, output when there is much of it", async () => {
  const made = terminal();
  const confirmed: number[] = [];
  const stream = new TerminalStream(made, (offset) => confirmed.push(offset));
  stream.snapshot({ offset: 1000, cols, rows, data: encoded("$ ") });
  expect(confirmed).toEqual([]);
  await settled(made);
  expect(confirmed).toEqual([1000]);
  stream.output({ offset: 1010, data: encoded("x".repeat(10)) });
  await settled(made);
  expect(confirmed).toEqual([1000]);
  stream.output({ offset: 41_010, data: encoded("y".repeat(40_000)) });
  await settled(made);
  expect(confirmed).toEqual([1000, 41_010]);
});

test("the window answers nothing a program asks", async () => {
  const made = terminal();
  const typed: string[] = [];
  onlyTyped(made as unknown as WindowTerminal, (data) => typed.push(data));
  const questions = [
    "\x1b[c", "\x1b[0c", "\x1b[>c", "\x1b[=c", "\x1b[5n", "\x1b[6n", "\x1b[?6n", "\x1b[?996n", "\x1b[>q", "\x1b[?u",
    "\x1b[?2004$p", "\x1b[4$p", "\x1b[14t", "\x1b[16t", "\x1b[18t", "\x1b[21t", "\x1bZ",
    "\x1bP$qm\x1b\\", "\x1bP$q q\x1b\\", "\x1bP+q544e\x1b\\",
    "\x1b]4;1;?\x07", "\x1b]10;?\x07", "\x1b]11;?\x1b\\", "\x1b]12;?\x07", "\x1b]52;c;?\x07",
    "\x1b[?1004h", "\x1b[?2031h",
  ];
  made.write(questions.join(""));
  await settled(made);
  expect(typed).toEqual([]);
  made.input("ls\r", true);
  expect(typed).toEqual(["ls\r"]);
});

test("bytes come through base64 whole", () => {
  const bytes = Uint8Array.from({ length: 20_000 }, (_, at) => at % 256);
  expect(toBytes(toBase64(bytes))).toEqual(bytes);
});
