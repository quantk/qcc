// The Vim mode's cursor on the timeline: a block of it, marked, that keys move, open, copy and
// quote, or a sentence of one. Moving it draws two marks anew and no row. What it goes through is
// `state/timelineCursor.ts`; the blocks of an answer are `replyDom.ts`.

import type { Virtualizer } from "@tanstack/react-virtual";
import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";

import { blockText } from "../../state/blockText";
import { keyMode, useKeyMode } from "../../state/keyMode";
import { HAST, codeIn, sourceBlocks, wordsOf } from "../../state/replyBlocks";
import { sentencesOf } from "../../state/sentences";
import { store } from "../../state/store";
import { startNote, startReply, useNoteDraft } from "../../state/threadNotes";
import {
  type Box,
  type CursorRow,
  LAST,
  type Place,
  type Spot,
  type Stop,
  type TimelineControls,
  VIEW_MARGIN,
  blockFrom,
  cursorPlace,
  inView,
  listenTimelineKeys,
  messageFrom,
  placeOf,
  scrollAt,
  scrollOnto,
  scrollWithin,
  sentenceFrom,
  stopsOf,
} from "../../state/timelineCursor";
import { stepKey } from "../../state/traceGroups";
import { wholeOutput } from "../../state/wholeOutputs";
import { remembersOpen } from "../../ui/kit";
import { copyText } from "../../util/clipboard";
import { Mark, TRIGGER, flash } from "./CursorMark";
import { charactersBefore, drawnBlocks, rangeIn, rangeOf, readBlock, rectOf, sentencesIn, squeezed } from "./replyDom";

const FOLDS = `${TRIGGER}, button[aria-expanded]:not([aria-haspopup])`;
const ROW = "[role=log] > ";
const CARD = "[data-waiting-card]";
/** How long a row brought into view may take to be drawn. */
const SETTLE_FRAMES = 10;
/** The popover a note is written in gives the focus back by itself first. */
const NOTE_CLOSES_MS = 50;

export type CursorTimeline = {
  threadId: string;
  archived: boolean;
  rows: readonly CursorRow[];
  memory: Map<string, unknown>;
  /** The group the agent works on stands unfolded unless the user folds it. */
  expand: boolean;
  viewport: RefObject<HTMLDivElement | null>;
  virtualizer: Virtualizer<HTMLDivElement, Element>;
  /** Keep the view still instead of following the end. */
  pin: () => void;
  /** Bring a row there, drawn or not, `offset` below the top, while what is around it is measured. */
  hold: (row: string, offset: number) => void;
  /** Back to the end and to following it. */
  follow: () => void;
  /** For a row that is the timeline's own line: does what its button does. False for the rest. */
  press: (row: CursorRow) => boolean;
  /** How much of what is above a message stays in view over it. */
  peek: number;
};

/** What copying or quoting takes. `range` is where it is drawn. */
type Taken = { text: string; quote: string; fragment: boolean; at?: number; range: Range | null };

/**
 * `at` is where the cursor is, null at the end, where it goes on with what comes. Given back: what
 * marks it, for `CursorMarks`, and what puts it where the mouse was pressed.
 */
export function useTimelineCursor(at: RefObject<Spot | null>, timeline: CursorTimeline): { mark: Mark; pressed: (target: EventTarget) => void } {
  const [mark] = useState(() => new Mark());
  const on = useKeyMode((state) => state.on);
  const latest = useRef(timeline);
  useLayoutEffect(() => {
    latest.current = timeline;
  });

  const [cursor] = useState(() => {
    const read = () => {
      const { rows, memory, expand, virtualizer } = latest.current;
      const stops = stopsOf(
        rows,
        ({ key, entry }) => remembersOpen(memory, key) ?? (expand && entry.phase !== "done"),
        (row) => (virtualizer.measurementsCache[row]?.size ?? 1) > 0,
      );
      return { stops, place: placeOf(stops, rows, at.current?.key ?? null) };
    };

    const rowElement = (row: number) => latest.current.viewport.current?.querySelector<HTMLElement>(`${ROW}[data-index="${row}"]`) ?? null;
    const elementOf = (stop: Stop): HTMLElement | null => {
      const row = rowElement(stop.row);
      if (!row || !stop.step) return row;
      return row.querySelector<HTMLElement>(`[data-entry-key="${CSS.escape(stop.key)}"]`);
    };

    /** The answer a stop is, or null for one taken as a whole. */
    const replyOf = (stop: Stop) => {
      const entry = stop.step ? null : latest.current.rows[stop.row]?.entry;
      return entry?.kind === "item" && entry.item.type === "agentMessage" ? entry.item : null;
    };
    const drawnIn = (stop: Stop) => {
      const row = replyOf(stop) ? rowElement(stop.row) : null;
      return row && drawnBlocks(row);
    };
    const countOf = (stop: Stop): number => {
      const reply = replyOf(stop);
      if (!reply) return 1;
      const drawn = rowElement(stop.row) ? (drawnIn(stop)?.length ?? 0) : sourceBlocks(reply.text).length;
      return Math.max(1, drawn);
    };
    /** Its last block may still be anything, so the cursor is there only as at the end. */
    const unfinished = (stop: Stop, block: number) => replyOf(stop)?.status === "pending" && block === countOf(stop) - 1;
    const sentencesOn = (stop: Stop, block: number): number => {
      if (unfinished(stop, block)) return 0;
      const drawn = drawnIn(stop);
      if (drawn) return sentencesIn(drawn[block]!).spans.length;
      const reply = replyOf(stop);
      const source = reply && !rowElement(stop.row) ? sourceBlocks(reply.text)[block] : undefined;
      if (source?.kind !== "text") return 0;
      const words = wordsOf(source.nodes, HAST);
      return sentencesOf(words.text, codeIn(words)).length;
    };

    const here = () => {
      const { stops, place } = read();
      const stop = stops[place];
      const spot = at.current?.key === stop?.key ? at.current : null;
      return {
        stops,
        place,
        stop,
        block: stop ? Math.min(spot ? spot.block : at.current ? 0 : LAST, countOf(stop) - 1) : 0,
        sentence: spot?.sentence ?? null,
      };
    };

    /** Shows where the cursor is, here and in the status line. */
    const show = () => {
      const { stops, place } = read();
      const stop = stops[place];
      if (!stop) {
        mark.set(null);
        cursorPlace.set(null);
        return;
      }
      const spot = at.current?.key === stop.key ? at.current : null;
      const sentence = spot?.sentence ?? null;
      mark.set({ key: stop.key, block: spot ? spot.block : at.current ? 0 : LAST, sentence, end: at.current === null });
      const entry = latest.current.rows[stop.row]?.entry;
      const on = stop.waiting ? "card" : sentence !== null ? "sentence" : replyOf(stop) ? "block" : stop.step || entry?.kind === "steps" ? "folds" : "entry";
      cursorPlace.set({ at: place + 1, of: stops.length, on });
    };

    const fromView = ({ top, bottom }: Box): Box | null => {
      const origin = latest.current.viewport.current?.getBoundingClientRect().top;
      return origin === undefined ? null : { top: top - origin, bottom: bottom - origin };
    };
    /** A group is its line; the steps under it are blocks of their own. */
    const boxOf = (stop: Stop, block: number, sentence: number | null = null): Box | null => {
      const { viewport, rows, virtualizer } = latest.current;
      const found = drawnIn(stop)?.[block];
      if (found) {
        const { words, spans } = sentence === null ? { words: null, spans: [] } : sentencesIn(found);
        const span = sentence === null ? undefined : spans[sentence];
        return fromView(words && span ? rangeIn(words, span).getBoundingClientRect() : rectOf(found));
      }
      const whole = elementOf(stop);
      const element = !stop.step && rows[stop.row]?.entry?.kind === "steps" ? (whole?.querySelector(TRIGGER) ?? whole) : whole;
      if (element) return fromView(element.getBoundingClientRect());
      const measured = virtualizer.measurementsCache[stop.row];
      const view = viewport.current;
      return measured && view ? { top: measured.start - view.scrollTop, bottom: measured.end - view.scrollTop } : null;
    };

    /** Whether it went to a card that waits for the user, and not to the timeline as a whole. */
    const focusOn = (stop: Stop | undefined): boolean => {
      const card = stop?.waiting ? elementOf(stop)?.querySelector<HTMLElement>(CARD) : null;
      if (card && !card.hasAttribute("tabindex")) card.tabIndex = -1;
      (card ?? latest.current.viewport.current)?.focus({ preventScroll: true });
      return !!card;
    };

    const put = (stop: Stop, block: number, sentence: number | null = null) => {
      at.current = { key: stop.key, block, sentence };
      show();
    };

    const follow = (stop: Stop) => {
      at.current = null;
      show();
      latest.current.follow();
      focusOn(stop);
    };

    const scrollBy = (by: number) => {
      const view = latest.current.viewport.current;
      latest.current.pin();
      if (view) view.scrollTop += by;
    };

    const land = (stops: readonly Stop[], to: Place & { sentence?: number | null; whole?: boolean }, by: number, scrollTo = scrollOnto) => {
      const { place, block, sentence = null, whole = false } = to;
      const stop = stops[place];
      const view = latest.current.viewport.current;
      if (!stop || !view) return;
      const last = place === stops.length - 1 && block === countOf(stop) - 1 && sentence === null;
      if (last && unfinished(stop, block)) {
        follow(stop);
        return;
      }
      put(stop, block, sentence);
      const element = elementOf(stop);
      const box = element && whole ? fromView(element.getBoundingClientRect()) : boxOf(stop, block, sentence);
      if (element && box) {
        const moved = scrollTo(box, view.clientHeight, by);
        scrollBy(moved);
        if (last && box.bottom - moved <= view.clientHeight) follow(stop);
        else focusOn(stop);
        return;
      }
      // Not drawn: its row is brought there first, and the block shown once it is in the page.
      latest.current.hold(latest.current.rows[stop.row]!.key, VIEW_MARGIN);
      const spot = at.current;
      const settle = (frames: number) =>
        requestAnimationFrame(() => {
          if (at.current !== spot) return;
          if (frames > 0 || !elementOf(stop)) {
            if (frames > -SETTLE_FRAMES) settle(frames - 1);
            return;
          }
          const drawn = boxOf(stop, Math.min(block, countOf(stop) - 1), sentence);
          const off = drawn ? scrollOnto(drawn, view.clientHeight, by) : 0;
          if (off !== 0) scrollBy(off);
          show();
          focusOn(stop);
        });
      settle(1);
    };

    /** The blocks in view, as the reader sees them. */
    const seen = (stops: readonly Stop[], view: number): (Place & { box: Box })[] => {
      const range = latest.current.virtualizer.range;
      return stops.flatMap((stop, place) => {
        if (range && (stop.row < range.startIndex - 1 || stop.row > range.endIndex + 1)) return [];
        return Array.from({ length: countOf(stop) }, (_, block) => ({ place, block, box: boxOf(stop, block) })).flatMap(
          ({ box, ...each }) => (box && inView(box, view) ? [{ ...each, box }] : []),
        );
      });
    };

    const controls: TimelineControls = {
      move(by) {
        const { stops, place, stop, block } = here();
        const view = latest.current.viewport.current?.clientHeight ?? 0;
        if (!stop) return;
        const box = boxOf(stop, block);
        const way = Math.sign(by);
        let from: Place = { place, block };
        let left = by;
        const away = box !== null && !inView(box, view);
        if (box && away) {
          // The reader has scrolled away: go on from what they see.
          const visible = seen(stops, view);
          const near = box.bottom <= VIEW_MARGIN ? visible[0] : visible.at(-1);
          if (near) {
            from = near;
            left = by - way;
          }
        } else if (box && Math.abs(by) === 1) {
          const within = scrollWithin(box, view, by);
          if (within !== 0) {
            put(stop, block);
            scrollBy(within);
            focusOn(stop);
            return;
          }
        }
        const to = blockFrom(from, left, stops.length, (each) => countOf(stops[each]!));
        if (to) land(stops, to, by, away && Math.abs(by) === 1 ? scrollAt : scrollOnto);
        else if (by > 0) follow(stops.at(-1)!);
        else land(stops, { place: 0, block: 0 }, by);
      },
      toEntry(by) {
        const { stops, place } = here();
        const to = place + by;
        if (to >= stops.length) controls.toEnd();
        // Read from its start, whichever side it is entered from.
        else land(stops, { place: Math.max(0, to), block: 0, whole: true }, 1);
      },
      toSentence(by) {
        const { stops, place, block, sentence } = here();
        const to = sentenceFrom(
          { place, block, sentence },
          by,
          stops.length,
          (each) => countOf(stops[each]!),
          (each, block) => sentencesOn(stops[each]!, block),
        );
        if (to) land(stops, to, by);
      },
      leaveSentence() {
        const { stop, block, sentence } = here();
        if (!stop || sentence === null) return false;
        put(stop, block);
        return true;
      },
      toMessage(by) {
        const { stops, place } = read();
        const target = messageFrom(stops, place, by);
        const stop = target === null ? undefined : stops[target];
        if (!stop) {
          if (by > 0) controls.toEnd();
          else controls.toStart();
          return;
        }
        put(stop, 0);
        latest.current.hold(stop.key, latest.current.peek);
        focusOn(stop);
      },
      halfPage(by) {
        const { stops, stop, block } = here();
        const view = latest.current.viewport.current;
        if (!view || !stop) return;
        const height = view.clientHeight;
        const before = view.scrollTop;
        const box = boxOf(stop, block);
        // The cursor keeps its place on the screen.
        const spot = Math.max(VIEW_MARGIN, Math.min(height - VIEW_MARGIN, box?.top ?? 0));
        scrollBy((by * height) / 2);
        if (Math.abs(view.scrollTop - before) < 1) {
          if (by > 0) follow(stops.at(-1)!);
          else land(stops, { place: 0, block: 0 }, -1);
          return;
        }
        const visible = seen(stops, height);
        const next = visible.findLast((each) => each.box.top <= spot + 1) ?? visible[0];
        // A tall row not drawn yet: the cursor follows with the next key.
        if (!next) return;
        const under = stops[next.place]!;
        if (unfinished(under, next.block)) at.current = null;
        else at.current = { key: under.key, block: next.block, sentence: null };
        show();
        focusOn(under);
      },
      toStart() {
        const stop = read().stops[0];
        if (!stop) return;
        put(stop, 0);
        latest.current.hold(latest.current.rows[0]!.key, Number.MAX_SAFE_INTEGER);
        focusOn(stop);
      },
      toEnd() {
        const stop = read().stops.at(-1);
        if (stop) follow(stop);
      },
      toggle() {
        const { stop, block } = here();
        const row = stop && latest.current.rows[stop.row];
        if (!stop || !row) return;
        if (stop.waiting) {
          if (!controls.choose(1)) focusOn(stop);
          return;
        }
        if (stop.key === row.key && latest.current.press(row)) return;
        // What it opens grows down from it, so the cursor stays on it.
        const found = drawnIn(stop)?.[block]?.nodes[0];
        const folds = (found instanceof Element ? found : elementOf(stop))?.querySelector<HTMLElement>(FOLDS);
        if (!folds) return;
        put(stop, block);
        folds.click();
        focusOn(stop);
      },
      copy(whole) {
        if (readFirst(() => controls.copy(whole))) return;
        const taken = take(whole);
        if (!taken) return;
        void copyText(taken.text).then((copied) => {
          if (copied) flash(taken.range);
          else store().notify("Could not copy to the clipboard");
        });
      },
      reply(whole) {
        if (readFirst(() => controls.reply(whole))) return;
        const { stop } = here();
        const taken = latest.current.archived ? null : take(whole);
        if (!stop || !taken) return;
        const { quote, fragment, at } = taken;
        startReply(latest.current.threadId, { entryKey: stop.key, quote, fragment, at });
      },
      note(whole) {
        if (readFirst(() => controls.note(whole))) return;
        const { stop, block, sentence } = here();
        const taken = latest.current.archived ? null : take(whole);
        if (!stop || !taken) return;
        // Where the cursor is to be found again once the note is written.
        put(stop, block, sentence);
        latest.current.pin();
        const { quote, fragment, at } = taken;
        startNote(latest.current.threadId, { entryKey: stop.key, quote, fragment, at });
      },
      choose(by) {
        const { stop } = here();
        const card = stop?.waiting ? elementOf(stop)?.querySelector<HTMLElement>(CARD) : null;
        // One with keys of its own goes through its answers by itself.
        if (!card || card.dataset.waitingCard === "keys") return false;
        const buttons = [...card.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), textarea:not(:disabled)")];
        if (buttons.length === 0) return false;
        const chosen = buttons.indexOf(document.activeElement as HTMLElement);
        const next = chosen === -1 ? (by > 0 ? by - 1 : buttons.length + by) : chosen + by;
        buttons[Math.max(0, Math.min(buttons.length - 1, next))]!.focus();
        return true;
      },
      toWaiting() {
        const { stops } = read();
        const place = stops.findIndex((stop) => stop.waiting);
        if (place !== -1) land(stops, { place, block: 0 }, 1);
      },
      focus() {
        const { stops, place } = read();
        focusOn(stops[place]);
      },
    };

    const nothing = (why = "There is no text in this block") => {
      store().notify(why);
      return null;
    };

    const entryAt = (stop: Stop | undefined) => {
      const row = stop && latest.current.rows[stop.row];
      return stop?.step && row?.entry?.kind === "steps"
        ? row.entry.entries.find((step) => stepKey(row.key, step.key) === stop.key)
        : row?.entry;
    };

    /** Whether the step under the cursor has an output to read first; `then` runs once it is read, unless the cursor went on. */
    const readFirst = (then: () => void): boolean => {
      const { stop } = here();
      const entry = entryAt(stop);
      if (!stop || entry?.kind !== "item" || wholeOutput(entry.item, store().getState().wholeOutputs) !== null) return false;
      const thread = latest.current.rows[stop.row]?.source?.id ?? latest.current.threadId;
      void store()
        .readOutput(thread, entry.item)
        .then((output) => {
          if (output === null) store().notify("Could not read the whole output");
          else if (here().stop?.key === stop.key) then();
        });
      return true;
    };

    /** What is under the cursor. What draws no words and has none written has nothing to give. */
    const take = (whole: boolean): Taken | null => {
      const { stop, block, sentence } = here();
      const row = stop && latest.current.rows[stop.row];
      if (!stop || !row) return null;
      const element = elementOf(stop);
      const drawn = whole ? null : drawnIn(stop);
      const found = drawn?.[block];
      if (drawn && found) {
        if (unfinished(stop, block)) return nothing("This block is still being written");
        if (sentence !== null) {
          const { words, spans } = sentencesIn(found);
          const span = spans[sentence];
          if (span) {
            const range = rangeIn(words, span);
            const text = squeezed(words.text.slice(span.start, span.end));
            return { text, quote: text, fragment: true, at: charactersBefore(range), range };
          }
        }
        const range = rangeOf(found);
        const written = sourceBlocks(replyOf(stop)!.text);
        const source = written.length === drawn.length ? written[block]!.source : "";
        const read = found.nodes.some((node) => node instanceof HTMLElement && node.localName === "figure") ? "" : readBlock(found);
        // A diagram and a picture are quoted by what they were drawn from.
        const [text, quote] = [source || read, read || source];
        return text === "" ? nothing() : { text, quote, fragment: true, at: charactersBefore(range), range };
      }
      const entry = entryAt(stop);
      const outputs = store().getState().wholeOutputs;
      const text = ((entry && blockText(entry, (item) => wholeOutput(item, outputs))) ?? element?.innerText ?? "").trim();
      if (text === "") return nothing();
      const range = element && document.createRange();
      range?.selectNodeContents(element!.querySelector("[data-note-text]") ?? element!);
      return { text, quote: text, fragment: false, range };
    };

    const pressed = (target: EventTarget) => {
      if (!keyMode.get().on || !(target instanceof Element)) return;
      const row = target.closest<HTMLElement>(`${ROW}[data-index]`)?.dataset.index;
      if (row === undefined) return;
      const step = target.closest<HTMLElement>("[data-entry-key]")?.dataset.entryKey;
      const { stops } = read();
      const own = stops.filter((stop) => stop.row === Number(row));
      const stop = own.find((each) => each.step && each.key === step) ?? own[0];
      if (!stop) return;
      const drawn = drawnIn(stop);
      // The last to have it: a list item comes before those nested in it.
      const block = drawn ? drawn.findLastIndex(({ nodes }) => nodes.some((node) => node.contains(target) || target === node.parentNode)) : 0;
      const last = stop === stops.at(-1) && (block === -1 || block === countOf(stop) - 1);
      at.current = last ? null : { key: stop.key, block: block === -1 ? LAST : block, sentence: null };
      show();
    };

    return { read, focusOn, show, controls, pressed };
  });

  /** The waiting card that got the focus when the cursor came to it by itself: once, as the user may leave it. */
  const given = useRef<string | null>(null);
  // After every render: rows come and go, and a group folds by itself once the agent has answered.
  useLayoutEffect(() => {
    if (!on) {
      at.current = null;
      mark.set(null);
      return;
    }
    cursor.show();
    const { stops, place } = cursor.read();
    const stop = stops[place];
    if (!stop?.waiting) {
      given.current = null;
      return;
    }
    const { mode, zone } = keyMode.get();
    if (given.current === stop.key || mode !== "normal" || zone !== "main") return;
    const active = document.activeElement;
    if ((active === document.body || active === timeline.viewport.current) && cursor.focusOn(stop)) given.current = stop.key;
  });

  const { threadId } = timeline;
  useEffect(() => {
    if (!on) return;
    const { mode, zone } = keyMode.get();
    if (mode === "normal" && zone === "main" && document.activeElement === document.body) cursor.controls.focus();
    const stop = listenTimelineKeys(threadId, cursor.controls);
    return () => {
      stop();
      cursorPlace.set(null);
    };
  }, [on, threadId, cursor]);

  const writing = useNoteDraft(threadId) !== null;
  useEffect(() => {
    if (!on || !writing) return;
    // The note is written or given up: its field is gone, and with it the focus.
    return () => {
      setTimeout(() => {
        const active = document.activeElement;
        if (active !== null && active !== document.body && !latest.current.viewport.current?.contains(active)) return;
        keyMode.go("normal");
        keyMode.zone("main");
        cursor.controls.focus();
      }, NOTE_CLOSES_MS);
    };
  }, [on, writing, cursor]);

  return { mark, pressed: cursor.pressed };
}
