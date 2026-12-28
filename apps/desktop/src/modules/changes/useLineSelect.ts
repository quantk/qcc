// Picking lines of a diff: by dragging over their numbers, from one to another with Shift, or
// by selecting their text. The rows are drawn as they scroll by, so a drag is kept by the
// lines' indices and not by the elements it began in.

import { type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject, useCallback, useEffect, useRef, useState } from "react";

import type { LineRange } from "../../state/codePlace";

export type LinesPicked = LineRange & {
  path: string;
  by: "numbers" | "text";
  /** The text selected, when it is all in one line. */
  text?: string;
};

export type LineSelect = {
  /** What the button at a line's number does. */
  label: string;
  onSelect: (picked: LinesPicked) => void;
  /** A plain click in the code, which selects nothing. */
  onClear?: () => void;
  /** Keys pressed on the diff itself; true when it took the key. */
  onKey?: (event: KeyboardEvent<HTMLElement>) => boolean;
};

type Spot = { path: string; index: number };

/** How near an edge a drag scrolls the view, and how far with each frame. */
const EDGE = 32;
const STEP = 12;

const NUMBER = "[data-line-number]";
const ROW = "[data-source-line]";
const CODE = "[data-source-code]";

function spotOf(target: Element | null): Spot | null {
  const row = target?.closest<HTMLElement>(ROW);
  const path = row?.dataset.sourceDoc;
  return row && path !== undefined ? { path, index: Number(row.dataset.sourceLine) - 1 } : null;
}

function between(from: number, to: number): LineRange {
  return { from: Math.min(from, to), to: Math.max(from, to) };
}

export function useLineSelect(view: RefObject<HTMLElement | null>, select: LineSelect | undefined) {
  const [drag, setDrag] = useState<(LineRange & { path: string }) | null>(null);
  const latest = useRef(select);
  latest.current = select;
  /** The line a Shift-click picks up to. */
  const start = useRef<Spot | null>(null);
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  const onPointerDown = useCallback(
    (event: PointerEvent<HTMLElement>) => {
      const element = view.current;
      const target = event.target as Element;
      // A finger on the numbers scrolls; its tap comes as a click.
      if (!latest.current || !element || event.button !== 0 || event.pointerType === "touch") return;
      const spot = target.closest(NUMBER) ? spotOf(target) : null;
      if (!spot) return;
      stop.current?.();
      const from = event.shiftKey && start.current?.path === spot.path ? start.current : spot;
      start.current = from;
      let to = spot.index;
      let pointer = { x: event.clientX, y: event.clientY };
      let frame = 0;
      const { path } = spot;
      const draw = () => setDrag({ path, ...between(from.index, to) });
      const follow = () => {
        const box = element.getBoundingClientRect();
        const y = Math.min(Math.max(pointer.y, box.top + 1), box.bottom - 2);
        const over = spotOf(document.elementFromPoint(box.left + box.width / 2, y));
        if (over?.path !== path || over.index === to) return;
        to = over.index;
        draw();
      };
      const scroll = () => {
        const box = element.getBoundingClientRect();
        const by = pointer.y < box.top + EDGE ? -STEP : pointer.y > box.bottom - EDGE ? STEP : 0;
        if (by !== 0) {
          element.scrollTop += by;
          follow();
        }
        frame = requestAnimationFrame(scroll);
      };
      const move = (moved: globalThis.PointerEvent) => {
        pointer = { x: moved.clientX, y: moved.clientY };
        follow();
      };
      const end = () => {
        cancelAnimationFrame(frame);
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        window.removeEventListener("pointercancel", end);
        stop.current = null;
        setDrag(null);
      };
      const up = () => {
        end();
        latest.current?.onSelect({ path, ...between(from.index, to), by: "numbers" });
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
      window.addEventListener("pointercancel", end);
      stop.current = end;
      frame = requestAnimationFrame(scroll);
      draw();
    },
    [view],
  );

  const onMouseDown = useCallback(
    (event: MouseEvent<HTMLElement>) => {
      const target = event.target as Element;
      if (!latest.current || event.button !== 0) return;
      if (target.closest(NUMBER)) {
        // Or the drag would select the text it goes over.
        event.preventDefault();
        view.current?.focus({ preventScroll: true });
        return;
      }
      if (!target.closest(CODE)) return;
      const up = () => {
        // The selection of a click is let go only after its events.
        setTimeout(() => {
          const picked = view.current && textPicked(view.current);
          if (picked) {
            start.current = { path: picked.path, index: picked.from };
            latest.current?.onSelect(picked);
          } else latest.current?.onClear?.();
        });
      };
      window.addEventListener("mouseup", up, { once: true });
    },
    [view],
  );

  /** True when the click was on a line's number, which is not a place in the code. */
  const onClick = useCallback((event: MouseEvent<HTMLElement>): boolean => {
    const target = event.target as Element;
    if (!latest.current || !target.closest(NUMBER)) return false;
    const spot = spotOf(target);
    const touched = (event.nativeEvent as globalThis.PointerEvent).pointerType === "touch";
    if (touched && spot && !target.closest("button")) {
      start.current = spot;
      latest.current.onSelect({ path: spot.path, from: spot.index, to: spot.index, by: "numbers" });
    }
    return true;
  }, []);

  const holds = (path: string, index: number) => drag?.path === path && index >= drag.from && index <= drag.to;
  return { onPointerDown, onMouseDown, onClick, holds };
}

/** The lines of one file the text selected is in. */
function textPicked(view: HTMLElement): LinesPicked | null {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  if (!view.contains(range.startContainer)) return null;
  let picked = null as LinesPicked | null;
  for (const code of view.querySelectorAll<HTMLElement>(CODE)) {
    if (!range.intersectsNode(code)) continue;
    const part = document.createRange();
    part.selectNodeContents(code);
    if (range.compareBoundaryPoints(Range.START_TO_START, part) > 0) part.setStart(range.startContainer, range.startOffset);
    if (range.compareBoundaryPoints(Range.END_TO_END, part) < 0) part.setEnd(range.endContainer, range.endOffset);
    const text = part.toString();
    const spot = spotOf(code);
    // A selection may end at the very start of the line after it.
    if (!text || !spot) continue;
    if (!picked) picked = { path: spot.path, from: spot.index, to: spot.index, by: "text", text };
    else if (spot.path === picked.path) {
      picked = { path: picked.path, from: picked.from, to: spot.index, by: "text" };
    }
  }
  // A double click between words selects the space there.
  return picked && (picked.text === undefined || picked.text.trim()) ? picked : null;
}
