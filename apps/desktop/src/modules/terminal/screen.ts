// One terminal drawn in this window by xterm.js. It holds nothing that the daemon does not: taken away
// with its tab, it is made anew from a snapshot when the tab comes back.

import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";

import type { Thread } from "../../api/protocol.gen";
import { focusComposer, insertIntoComposer } from "../../state/composerInput";
import { keyMode } from "../../state/keyMode";
import { scrollsItself } from "../../state/scrollers";
import { store } from "../../state/store";
import { quotedOutput } from "../../state/terminals";
import { matchesShortcut } from "../../ui/registry";
import { copyText } from "../../util/clipboard";
import { Finder } from "./finder";
import { COPY_KEY, FIND_KEY, PASTE_KEY, isWindowKey } from "./keys";
import { LinkFinder, follows, isWebAddress, openAddress } from "./links";
import { addView, drawn, fail, live, removeView } from "./live";
import { DARK, currentLook, fontOf } from "./look";
import { onlyTyped } from "./silence";
import { TerminalStream, toBase64 } from "./stream";
import { GhosttyWidthsAddon } from "./widths";
import { invoke } from "../../api/invoke";

/** As many lines as the daemon keeps. */
const HISTORY_LINES = 10_000;
const SCROLLBAR = 10;
/** A program redraws all it has at each change of size, so a dragged edge tells of some. */
const RESIZE_MS = 60;

export type ScreenEvents = {
  thread: () => Thread;
  selected: (any: boolean) => void;
  find: () => void;
  found: (found: { active: number; total: number }) => void;
  /** What a click with Ctrl would open. */
  pointed: (address: string | null) => void;
};

export class Screen {
  private readonly terminal: Terminal;
  private readonly search = new Finder();
  private readonly view: number;
  private readonly cleanups: (() => void)[] = [];
  private asked = { cols: 0, rows: 0, claim: false };
  private lastAsked = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** The key the window is to hear of. */
  private passed: KeyboardEvent | null = null;

  constructor(
    private readonly host: HTMLElement,
    id: string,
    private readonly events: ScreenEvents,
  ) {
    const terminal = new Terminal({
      ...fontOf(host),
      allowProposedApi: true,
      theme: currentLook().theme,
      lineHeight: 1.2,
      scrollback: HISTORY_LINES,
      scrollbar: { width: SCROLLBAR },
      minimumContrastRatio: 4.5,
      // As Ghostty does.
      reflowCursorLine: true,
      linkHandler: {
        activate: (event, url) => follows(event) && openAddress(events.thread().id, url),
        // The text of such a link is the program's, so the address itself is told.
        hover: (_, url) => events.pointed(isWebAddress(url) ? url : null),
        leave: () => events.pointed(null),
        allowNonHttpProtocols: false,
      },
    });
    this.terminal = terminal;
    terminal.loadAddon(new GhosttyWidthsAddon());
    terminal.loadAddon(this.search);
    terminal.open(host);
    drawFast(terminal);
    terminal.registerLinkProvider(new LinkFinder(terminal, events.thread, events.pointed));
    this.search.onDidChangeResults(({ resultIndex, resultCount }) => events.found({ active: resultIndex + 1, total: resultCount }));
    terminal.onSelectionChange(() => events.selected(terminal.hasSelection()));

    const { api } = store();
    const stream = new TerminalStream(terminal, (offset) => void api.call("terminal.ack", { view: this.view, offset }).catch(() => {}));
    this.view = addView(stream);
    const send = (bytes: Uint8Array) => {
      // xterm.js tells a program that the focus is lost, also as the terminal is taken away.
      if (!live(id)) return;
      this.claim();
      api.call("terminal.input", { terminal: id, data: toBase64(bytes) }).catch(fail);
    };
    onlyTyped(terminal, (data) => send(new TextEncoder().encode(data)));
    // Reports of the mouse in the old encoding, a byte for each character.
    terminal.onBinary((data) => send(Uint8Array.from(data, (char) => char.charCodeAt(0))));
    api.call("terminal.attach", { terminal: id, view: this.view }).catch(fail);

    this.listenToKeys();
    this.listenToRoom();
    const dark = matchMedia(DARK);
    const recolor = () => (terminal.options.theme = currentLook().theme);
    dark.addEventListener("change", recolor);
    this.cleanups.push(() => dark.removeEventListener("change", recolor));
    this.cleanups.push(drawn(id, () => this.focus()));
    this.cleanups.push(scrollsItself({ element: host, scrollBy: (pixels) => this.scrollBy(pixels) }));
  }

  dispose(): void {
    clearTimeout(this.timer);
    for (const cleanup of this.cleanups) cleanup();
    removeView(this.view);
    store().api.call("terminal.detach", { view: this.view }).catch(() => {});
    this.terminal.dispose();
  }

  focus(): void {
    this.terminal.focus();
  }

  /** The shell is gone: what is left can be read. */
  end(): void {
    this.terminal.options.disableStdin = true;
    this.terminal.options.cursorInactiveStyle = "none";
    this.terminal.blur();
  }

  private scrollBy(pixels: number): void {
    const cell = this.terminal.dimensions?.css.cell.height;
    if (!cell) return;
    const all = this.terminal.buffer.active.length;
    this.terminal.scrollLines(Math.max(-all, Math.min(all, Math.round(pixels / cell))));
  }

  selection(): string {
    return this.terminal.getSelection();
  }

  copy(): void {
    const text = this.selection();
    if (text !== "") void copyText(text).then((copied) => copied || store().notify("The clipboard could not be written"));
  }

  paste(): void {
    this.focus();
    // Only the app's own process may read the clipboard; it pastes into what has the focus.
    invoke("paste").catch(fail);
  }

  quote(name: string): void {
    const { id } = this.events.thread();
    insertIntoComposer(id, quotedOutput(name, this.selection()));
    focusComposer(id);
  }

  selectAll(): void {
    this.terminal.selectAll();
  }

  findNext(text: string, options: { back?: boolean; incremental?: boolean } = {}): void {
    if (text === "") return this.stopFinding();
    const { found, current } = currentLook().search;
    const decorations = {
      matchBackground: found,
      matchOverviewRuler: found,
      activeMatchBackground: current,
      activeMatchColorOverviewRuler: current,
    };
    if (options.back) this.search.findPrevious(text, { decorations });
    else this.search.findNext(text, { decorations, incremental: options.incremental ?? false });
  }

  stopFinding(): void {
    this.search.clearDecorations();
    this.terminal.clearSelection();
    this.events.found({ active: 0, total: 0 });
  }

  private listenToKeys(): void {
    const own: readonly [string, () => void][] = [
      [COPY_KEY, () => this.copy()],
      [FIND_KEY, () => this.events.find()],
    ];
    this.terminal.attachCustomKeyEventHandler((event) => {
      if (event.type !== "keydown") return true;
      const act = own.find(([shortcut]) => matchesShortcut(event, shortcut))?.[1];
      if (act) {
        event.preventDefault();
        act();
        return false;
      }
      // Chromium pastes by it, which xterm.js then hears of.
      if (matchesShortcut(event, PASTE_KEY)) return false;
      const unread = this.terminal.options.disableStdin && keyMode.get().on;
      if (!unread && !isWindowKey(event)) return true;
      this.passed = event;
      return false;
    });
    // xterm.js lets most keys go on up to the window, where they would be commands.
    const stop = (event: KeyboardEvent) => event !== this.passed && event.stopPropagation();
    this.host.addEventListener("keydown", stop);
    this.cleanups.push(() => this.host.removeEventListener("keydown", stop));
  }

  private listenToRoom(): void {
    const observer = new ResizeObserver(() => {
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.fit(), Math.max(0, this.lastAsked + RESIZE_MS - performance.now()));
    });
    observer.observe(this.host);
    const focused = () => this.claim();
    this.host.addEventListener("focusin", focused);
    window.addEventListener("focus", focused);
    this.cleanups.push(() => {
      observer.disconnect();
      this.host.removeEventListener("focusin", focused);
      window.removeEventListener("focus", focused);
    });
    this.fit();
  }

  private worksHere(): boolean {
    return document.hasFocus() && this.host.contains(document.activeElement);
  }

  /** The program is drawn at one size, that of the window the user works in. */
  private claim(): void {
    if (this.worksHere()) this.fit();
  }

  private fit(): void {
    const cell = this.terminal.dimensions?.css.cell;
    if (!cell || cell.width === 0 || this.host.clientWidth === 0) return;
    const { paddingLeft, paddingRight, paddingTop, paddingBottom } = getComputedStyle(this.host);
    const width = this.host.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight) - SCROLLBAR;
    const height = this.host.clientHeight - parseFloat(paddingTop) - parseFloat(paddingBottom);
    const cols = Math.max(2, Math.floor(width / cell.width));
    const rows = Math.max(1, Math.floor(height / cell.height));
    const claim = this.worksHere();
    // Another window may have taken the size meanwhile, which shows in what is drawn.
    const drawn = this.terminal.cols === cols && this.terminal.rows === rows;
    const { asked } = this;
    const sent = asked.cols === cols && asked.rows === rows && (asked.claim || !claim);
    if (sent && (drawn || !claim)) return;
    this.asked = { cols, rows, claim };
    this.lastAsked = performance.now();
    store().api.call("terminal.resize", { view: this.view, cols, rows, claim }).catch(fail);
  }
}

/** On the graphics card where there is one that works; else xterm.js draws elements of the page. */
function drawFast(terminal: Terminal): void {
  try {
    const webgl = new WebglAddon();
    webgl.onContextLoss(() => webgl.dispose());
    terminal.loadAddon(webgl);
  } catch (error) {
    console.info("the terminal is drawn without WebGL:", error);
  }
}
