// The Vim mode's cursor on the timeline: a block of it, marked, that keys move, open, copy and
// quote. Moving it draws two marks anew and no row. What it goes through is `state/timelineCursor.ts`.

import type { Virtualizer } from "@tanstack/react-virtual";
import { type RefObject, createContext, memo, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";

import { blockText } from "../../state/blockText";
import { keyMode, useKeyMode } from "../../state/keyMode";
import { store } from "../../state/store";
import { startNote, startReply } from "../../state/threadNotes";
import {
  type Box,
  type CursorRow,
  type Stop,
  type TimelineControls,
  VIEW_MARGIN,
  inView,
  listenTimelineKeys,
  messageFrom,
  placeOf,
  scrollAt,
  scrollOnto,
  scrollWithin,
  stepKey,
  stopsOf,
} from "../../state/timelineCursor";
import { remembersOpen } from "../../ui/kit";
import { copyText } from "../../util/clipboard";
import { cn } from "@/lib/utils";

const COPIED_MS = 250;
const TRIGGER = '[data-slot="trace-collapsible-trigger"]';
const FOLDS = `${TRIGGER}, button[aria-expanded]:not([aria-haspopup])`;
const ROW = "[role=log] > ";
const CARD = "[data-waiting-card]";

class Mark {
  private listeners = new Set<() => void>();
  key: string | null = null;
  copied: string | null = null;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  set(key: string | null, copied: string | null = this.copied) {
    if (this.key === key && this.copied === copied) return;
    this.key = key;
    this.copied = copied;
    for (const listener of this.listeners) listener();
  }

  flash(key: string) {
    this.set(this.key, key);
    setTimeout(() => this.copied === key && this.set(this.key, null), COPIED_MS);
  }
}

const MarkContext = createContext<Mark | null>(null);
export const CursorMarks = MarkContext.Provider;

/** Stands behind the block it is drawn in, which must be positioned. `heading`: only behind the line that folds it. */
export const CursorMark = memo(function CursorMark({ at, heading = false }: { at: string; heading?: boolean }) {
  const mark = useContext(MarkContext);
  const state = useSyncExternalStore(mark?.subscribe ?? never, () => (mark?.key !== at ? "none" : mark.copied === at ? "copied" : "here"));
  const element = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const line = heading && element.current?.parentElement?.querySelector<HTMLElement>(TRIGGER);
    if (line) element.current!.style.height = `${line.offsetHeight + 8}px`;
  }, [state, heading]);
  if (state === "none") return null;
  return (
    <div
      ref={element}
      aria-hidden
      data-cursor
      className={cn(
        "pointer-events-none absolute -inset-x-3 -inset-y-1 -z-10 hidden rounded-md border-l-2 border-border bg-muted/60 in-[[data-key-zone]]:block",
        "in-data-[key-zone=main]:border-primary in-data-[key-zone=main]:bg-primary/8",
        state === "copied" && "in-data-[key-zone=main]:bg-primary/30",
      )}
    />
  );
});

const never = () => () => {};

export type CursorTimeline = {
  threadId: string;
  archived: boolean;
  rows: readonly CursorRow[];
  memory: Map<string, unknown>;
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

/**
 * `at` is the key of the block under the cursor, null at the end, where it goes on with what comes.
 * Given back: what marks it, for `CursorMarks`, and what puts it where the mouse was pressed.
 */
export function useTimelineCursor(at: RefObject<string | null>, timeline: CursorTimeline): { mark: Mark; pressed: (target: EventTarget) => void } {
  const [mark] = useState(() => new Mark());
  const on = useKeyMode((state) => state.on);
  const latest = useRef(timeline);
  useLayoutEffect(() => {
    latest.current = timeline;
  });

  const [cursor] = useState(() => {
    const read = () => {
      const { rows, memory, virtualizer } = latest.current;
      const stops = stopsOf(
        rows,
        ({ key, entry }) => remembersOpen(memory, key) ?? entry.live,
        (row) => (virtualizer.measurementsCache[row]?.size ?? 1) > 0,
      );
      return { stops, place: placeOf(stops, rows, at.current) };
    };

    const rowElement = (row: number) => latest.current.viewport.current?.querySelector<HTMLElement>(`${ROW}[data-index="${row}"]`) ?? null;
    const elementOf = (stop: Stop): HTMLElement | null => {
      const row = rowElement(stop.row);
      if (!row || !stop.step) return row;
      return row.querySelector<HTMLElement>(`[data-entry-key="${CSS.escape(stop.key)}"]`);
    };
    /** A group is its line; the steps under it are blocks of their own. */
    const boxOf = (stop: Stop): Box | null => {
      const { viewport, rows, virtualizer } = latest.current;
      const view = viewport.current;
      if (!view) return null;
      const block = elementOf(stop);
      const element = !stop.step && rows[stop.row]?.entry?.kind === "steps" ? (block?.querySelector(TRIGGER) ?? block) : block;
      if (element) {
        const { top, bottom } = element.getBoundingClientRect();
        const origin = view.getBoundingClientRect().top;
        return { top: top - origin, bottom: bottom - origin };
      }
      const measured = virtualizer.measurementsCache[stop.row];
      return measured ? { top: measured.start - view.scrollTop, bottom: measured.end - view.scrollTop } : null;
    };

    /** Whether it went to a card that waits for the user, and not to the timeline as a whole. */
    const focusOn = (stop: Stop | undefined): boolean => {
      const card = stop?.waiting ? elementOf(stop)?.querySelector<HTMLElement>(CARD) : null;
      if (card && !card.hasAttribute("tabindex")) card.tabIndex = -1;
      (card ?? latest.current.viewport.current)?.focus({ preventScroll: true });
      return !!card;
    };

    const follow = (stop: Stop) => {
      at.current = null;
      mark.set(stop.key);
      latest.current.follow();
      focusOn(stop);
    };

    const scrollBy = (by: number) => {
      const view = latest.current.viewport.current;
      latest.current.pin();
      if (view) view.scrollTop += by;
    };

    const land = (stops: readonly Stop[], place: number, by: number, scrollTo = scrollOnto) => {
      const stop = stops[place];
      const view = latest.current.viewport.current;
      if (!stop || !view) return;
      at.current = stop.key;
      mark.set(stop.key);
      const box = boxOf(stop);
      if (elementOf(stop) && box) {
        const moved = scrollTo(box, view.clientHeight, by);
        scrollBy(moved);
        if (place === stops.length - 1 && box.bottom - moved <= view.clientHeight) follow(stop);
        else focusOn(stop);
        return;
      }
      // Not drawn: its row is brought there first, and the block shown once it is in the page.
      const row = latest.current.rows[stop.row]!.key;
      latest.current.hold(row, VIEW_MARGIN);
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          if (at.current !== stop.key) return;
          const drawn = elementOf(stop) && boxOf(stop);
          const off = drawn ? scrollOnto(drawn, view.clientHeight, by) : 0;
          if (off !== 0) scrollBy(off);
          focusOn(stop);
        }),
      );
    };

    /** The stops in view, as the reader sees them. */
    const seen = (stops: readonly Stop[], view: number) => {
      const range = latest.current.virtualizer.range;
      return stops.flatMap((stop, place) => {
        if (range && (stop.row < range.startIndex - 1 || stop.row > range.endIndex + 1)) return [];
        const box = boxOf(stop);
        return box && inView(box, view) ? [{ place, box }] : [];
      });
    };

    const controls: TimelineControls = {
      move(by) {
        const { stops, place } = read();
        const view = latest.current.viewport.current?.clientHeight ?? 0;
        const stop = stops[place];
        if (!stop) return;
        const box = boxOf(stop);
        const way = Math.sign(by);
        let target = place + by;
        const away = box !== null && !inView(box, view);
        if (box && away) {
          // The reader has scrolled away: go on from what they see.
          const visible = seen(stops, view);
          const near = box.bottom <= VIEW_MARGIN ? visible[0] : visible.at(-1);
          if (near) target = near.place + by - way;
        } else if (box && Math.abs(by) === 1) {
          const within = scrollWithin(box, view, by);
          if (within !== 0) {
            at.current = stop.key;
            scrollBy(within);
            focusOn(stop);
            return;
          }
        }
        if (target >= stops.length && place === stops.length - 1) follow(stop);
        else land(stops, Math.max(0, Math.min(stops.length - 1, target)), by, away && Math.abs(by) === 1 ? scrollAt : scrollOnto);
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
        at.current = stop.key;
        mark.set(stop.key);
        latest.current.hold(stop.key, latest.current.peek);
        focusOn(stop);
      },
      halfPage(by) {
        const { stops, place } = read();
        const view = latest.current.viewport.current;
        const stop = stops[place];
        if (!view || !stop) return;
        const height = view.clientHeight;
        const before = view.scrollTop;
        const box = boxOf(stop);
        // The cursor keeps its place on the screen.
        const spot = Math.max(VIEW_MARGIN, Math.min(height - VIEW_MARGIN, box?.top ?? 0));
        scrollBy((by * height) / 2);
        if (Math.abs(view.scrollTop - before) < 1) {
          if (by > 0) follow(stops.at(-1)!);
          else land(stops, 0, -1);
          return;
        }
        let nearest = by > 0 ? stops.length - 1 : 0;
        const boxes = stops.map((each) => {
          const measured = latest.current.virtualizer.measurementsCache[each.row];
          const far = !measured || measured.end - view.scrollTop < 0 || measured.start - view.scrollTop > height;
          return far ? null : boxOf(each);
        });
        const under = boxes.findLastIndex((each) => each !== null && each.top <= spot + 1);
        const first = boxes.findIndex((each) => each !== null);
        if (under !== -1 || first !== -1) nearest = under !== -1 ? under : first;
        const next = stops[nearest]!;
        at.current = next.key;
        mark.set(next.key);
        focusOn(next);
      },
      toStart() {
        const { stops } = read();
        const stop = stops[0];
        if (!stop) return;
        at.current = stop.key;
        mark.set(stop.key);
        latest.current.hold(latest.current.rows[0]!.key, Number.MAX_SAFE_INTEGER);
        focusOn(stop);
      },
      toEnd() {
        const stop = read().stops.at(-1);
        if (stop) follow(stop);
      },
      toggle() {
        const { stops, place } = read();
        const stop = stops[place];
        const row = stop && latest.current.rows[stop.row];
        if (!stop || !row) return;
        if (stop.waiting) {
          if (!controls.choose(1)) focusOn(stop);
          return;
        }
        if (stop.key === row.key && latest.current.press(row)) return;
        // What it opens grows down from it, so the cursor stays on it.
        const folds = elementOf(stop)?.querySelector<HTMLElement>(FOLDS);
        if (!folds) return;
        at.current = stop.key;
        mark.set(stop.key);
        folds.click();
        focusOn(stop);
      },
      copy() {
        const block = current();
        if (!block) return;
        void copyText(block.text).then((copied) => {
          if (copied) mark.flash(block.stop.key);
          else store().notify("Could not copy to the clipboard");
        });
      },
      reply() {
        const block = current();
        if (block && !latest.current.archived) startReply(latest.current.threadId, { entryKey: block.stop.key, quote: block.text, fragment: false });
      },
      note() {
        const block = current();
        if (!block || latest.current.archived) return;
        latest.current.pin();
        startNote(latest.current.threadId, { entryKey: block.stop.key, quote: block.text, fragment: false });
      },
      choose(by) {
        const { stops, place } = read();
        const stop = stops[place];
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
        if (place !== -1) land(stops, place, 1);
      },
      focus() {
        const { stops, place } = read();
        focusOn(stops[place]);
      },
    };

    /** The block under the cursor with its text; what draws no words has nothing to copy or quote. */
    const current = (): { stop: Stop; text: string } | null => {
      const { stops, place } = read();
      const stop = stops[place];
      const row = stop && latest.current.rows[stop.row];
      if (!stop || !row) return null;
      const entry =
        stop.step && row.entry?.kind === "steps" ? row.entry.entries.find((step) => stepKey(row.key, step.key) === stop.key) : row.entry;
      const text = ((entry && blockText(entry)) ?? elementOf(stop)?.innerText ?? "").trim();
      if (text === "") {
        store().notify("There is no text in this block");
        return null;
      }
      return { stop, text };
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
      at.current = stop === stops.at(-1) ? null : stop.key;
      mark.set(stop.key);
    };

    return { read, focusOn, controls, pressed };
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
    const { stops, place } = cursor.read();
    const stop = stops[place];
    mark.set(stop?.key ?? null);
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
    return listenTimelineKeys(threadId, cursor.controls);
  }, [on, threadId, cursor]);

  return { mark, pressed: cursor.pressed };
}
