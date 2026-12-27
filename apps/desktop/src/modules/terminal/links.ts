// What of the output can be followed: web addresses, and files that are there. The output is not to be
// trusted, so a link goes only by a click with Ctrl, with its address told while the mouse is on it.

import type { IBufferCell, ILink, ILinkProvider, Terminal } from "@xterm/xterm";

import type { Thread } from "../../api/protocol.gen";
import { type FileRef, placeLabel, resolveFileRef } from "../../state/filePaths";
import { store } from "../../state/store";
import { openFile } from "../../ui/kit";
import { openExternal } from "../../ui/kit/openExternal";
import { ui } from "../../ui/registry";

export type Found = { start: number; end: number; text: string };

const URL_LIKE = /https?:\/\/[^\s"'`<>{}|\\^]+/gi;
const WORD = /[^\s"'`<>()[\]{}|,;=]+/g;
/** `src/a.rs:12:5: error` and `a.ts:3:the line`, as compilers and grep write it. */
const PLACED = /^(.+?:\d+(?::\d+)?):(?!\d+$).*$/;

function withoutTail(url: string): string {
  let end = url.replace(/[.,;:!?]+$/, "");
  for (const [open, close] of [["(", ")"], ["[", "]"]] as const) {
    while (end.endsWith(close) && end.split(close).length > end.split(open).length) end = end.slice(0, -1).replace(/[.,;:!?]+$/, "");
  }
  return end;
}

export function webAddresses(text: string): Found[] {
  return [...text.matchAll(URL_LIKE)].flatMap(({ index, 0: match }) => {
    const url = withoutTail(match);
    return URL.canParse(url) ? [{ start: index, end: index + url.length, text: url }] : [];
  });
}

/** Words that may be paths, outside of web addresses. */
export function pathWords(text: string): Found[] {
  const blank = webAddresses(text).reduce((rest, { start, end }) => rest.slice(0, start) + " ".repeat(end - start) + rest.slice(end), text);
  return [...blank.matchAll(WORD)].map(({ index, 0: match }) => {
    const word = (PLACED.exec(match)?.[1] ?? match).replace(/[.:]+$/, "");
    return { start: index, end: index + word.length, text: word };
  });
}

type Cell = { x: number; y: number };

/** The whole line around a row, however many rows it is wrapped to, and the cell of each character. */
function lineAround(terminal: Terminal, row: number): { text: string; cells: Cell[] } {
  const buffer = terminal.buffer.active;
  const MOST_ROWS = 30;
  let first = row;
  while (buffer.getLine(first)?.isWrapped && row - first < MOST_ROWS) first--;
  let text = "";
  const cells: Cell[] = [];
  let cell: IBufferCell | undefined;
  for (let y = first; y - first < 2 * MOST_ROWS; y++) {
    const line = buffer.getLine(y);
    if (!line || (y > first && !line.isWrapped)) break;
    for (let x = 0; x < terminal.cols; x++) {
      cell = line.getCell(x, cell);
      if (!cell || cell.getWidth() === 0) continue;
      const chars = cell.getChars() || " ";
      text += chars;
      for (let unit = 0; unit < chars.length; unit++) cells.push({ x: x + 1, y: y + 1 });
    }
  }
  return { text, cells };
}

export const isWebAddress = (url: string): boolean => /^https?:\/\//i.test(url) && URL.canParse(url);

export function openAddress(thread: string, url: string): void {
  if (!isWebAddress(url)) return;
  const target = ui.getSnapshot().linkTargets.find((each) => each.takes(url));
  if (target) target.open(thread, url);
  else openExternal(url);
}

export const follows = (event: MouseEvent): boolean => event.ctrlKey || event.metaKey;

const RECHECK_MS = 5000;

export class LinkFinder implements ILinkProvider {
  private readonly files = new Map<string, { there: boolean; asked: number }>();

  constructor(
    private readonly terminal: Terminal,
    private readonly thread: () => Thread,
    /** Tells what a click would open; null once the mouse is off it. */
    private readonly tell: (address: string | null) => void,
  ) {}

  provideLinks(row: number, callback: (links: ILink[] | undefined) => void): void {
    const { text, cells } = lineAround(this.terminal, row - 1);
    const at = ({ start, end }: Found) => ({ start: cells[start]!, end: cells[end - 1]! });
    const here = (found: Found) => found.end > found.start && at(found).start.y <= row && at(found).end.y >= row;
    const web = webAddresses(text).filter(here).map((found) => this.link(at(found), found.text, () => openAddress(this.thread().id, found.text)));
    const { id, cwd, environment } = this.thread();
    const roots = { cwd, source: environment?.source_dir ?? null };
    const files = pathWords(text).filter(here).flatMap((found) => {
      const ref = resolveFileRef(found.text, roots);
      return ref ? [{ found, ref }] : [];
    });
    this.look(id, files.map(({ ref }) => ref.path)).then(
      () => {
        const there = files.filter(({ ref }) => this.files.get(ref.path)?.there);
        const links = there.map(({ found, ref }) => this.link(at(found), `${ref.path}${placeLabel(ref)}`, () => this.open(ref)));
        callback([...web, ...links]);
      },
      () => callback(web),
    );
  }

  private open(ref: FileRef): void {
    openFile(this.thread().id, ref);
  }

  private async look(thread: string, paths: readonly string[]): Promise<void> {
    const now = Date.now();
    const unknown = [...new Set(paths)].filter((path) => now - (this.files.get(path)?.asked ?? 0) > RECHECK_MS);
    if (unknown.length === 0) return;
    const { found } = await store().api.call("thread.stat", { thread_id: thread, paths: unknown });
    const there = new Set(found.filter(({ dir }) => !dir).map(({ path }) => path));
    for (const path of unknown) this.files.set(path, { there: there.has(path), asked: now });
  }

  private link(range: ILink["range"], text: string, open: () => void): ILink {
    return {
      range,
      text,
      activate: (event) => follows(event) && open(),
      hover: () => this.tell(text),
      leave: () => this.tell(null),
    };
  }
}
