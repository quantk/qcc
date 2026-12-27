import { MessageSquarePlusIcon, QuoteIcon } from "lucide-react";
import { type RefObject, useCallback, useEffect, useRef, useState } from "react";

import { visibleLength } from "../../state/noteAnchor";
import { startNote, startReply } from "../../state/threadNotes";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/** In the frame's coordinates; `entryKey` is the timeline entry the selection starts in, which a note goes on. */
type Spot = { left: number; top: number; text: string; entryKey: string | null; at?: number };

const MARGIN = 8;
const GAP = 6;

function entryOf(node: Node): string | null {
  const element = node instanceof Element ? node : node.parentElement;
  return element?.closest<HTMLElement>("[data-entry-key]")?.dataset.entryKey ?? null;
}

/**
 * Visible characters before the selection in a reply that shows notes (`data-note-text`),
 * which tell apart two occurrences of the same passage.
 */
function offsetIn(range: Range): number | undefined {
  const node = range.startContainer;
  const element = node instanceof Element ? node : node.parentElement;
  const text = element?.closest("[data-note-text]");
  if (!text) return undefined;
  const before = document.createRange();
  before.setStart(text, 0);
  before.setEnd(node, range.startOffset);
  return visibleLength(before.toString());
}

/**
 * Drawn in `frame`, outside the scrolling `viewport`: the viewport contains its paint, so a
 * button inside it would scroll and clip with it. Composer selections are not the
 * viewport's and never offer it.
 */
export function QuoteSelection(props: {
  threadId: string;
  viewport: RefObject<HTMLElement | null>;
  frame: RefObject<HTMLElement | null>;
}) {
  const { threadId, viewport, frame } = props;
  const [spot, setSpot] = useState<Spot | null>(null);
  const button = useRef<HTMLDivElement>(null);
  const hide = useCallback(() => setSpot(null), []);

  // Only once the selection is made (mouse up or an extending key), not mid-drag.
  const offer = useCallback(() => {
    const view = viewport.current;
    const box = frame.current;
    const selection = window.getSelection();
    if (!view || !box || !selection || selection.isCollapsed || selection.rangeCount === 0) return hide();
    const { anchorNode, focusNode } = selection;
    if (!anchorNode || !focusNode || !view.contains(anchorNode) || !view.contains(focusNode)) return hide();
    const text = selection.toString();
    if (text.trim() === "") return hide();
    const range = selection.getRangeAt(selection.rangeCount - 1);
    // The engine does not list a range's boxes top first, and empty ones stand for line breaks.
    const lines = [...range.getClientRects()].filter((box) => box.width > 0 && box.height > 0);
    if (lines.length === 0) lines.push(range.getBoundingClientRect());
    const rect = lines.reduce((first, box) => (box.top < first.top ? box : first));
    const last = lines.reduce((end, box) => (box.bottom > end.bottom ? box : end));
    const bounds = box.getBoundingClientRect();
    if (last.bottom < bounds.top || rect.top > bounds.bottom) return hide();
    const width = button.current?.offsetWidth ?? 168;
    const height = button.current?.offsetHeight ?? 32;
    const left = Math.min(Math.max(rect.left - bounds.left, MARGIN), bounds.width - width - MARGIN);
    const above = rect.top - bounds.top - height - GAP;
    const below = last.bottom - bounds.top + GAP;
    const top = above >= MARGIN ? above : Math.max(MARGIN, Math.min(below, bounds.height - height - MARGIN));
    setSpot({ left, top, text, entryKey: entryOf(range.startContainer), at: offsetIn(range) });
  }, [viewport, frame, hide]);

  useEffect(() => {
    const view = viewport.current;
    if (!view) return;
    const release = () => requestAnimationFrame(offer);
    const key = (event: KeyboardEvent) => event.shiftKey && release();
    view.addEventListener("mouseup", release);
    view.addEventListener("keyup", key);
    return () => {
      view.removeEventListener("mouseup", release);
      view.removeEventListener("keyup", key);
    };
  }, [viewport, offer]);

  useEffect(() => {
    if (!spot) return;
    const view = viewport.current;
    const changed = () => {
      const selection = window.getSelection();
      if (!selection || selection.isCollapsed || selection.toString().trim() === "") hide();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      hide();
    };
    const press = (event: PointerEvent) => {
      if (!button.current?.contains(event.target as Node)) hide();
    };
    document.addEventListener("selectionchange", changed);
    document.addEventListener("keydown", escape);
    document.addEventListener("pointerdown", press, true);
    // The reader scrolling hides it; the view moving by itself (following a streaming
    // reply) carries it along with the selection.
    const follow = () => offer();
    view?.addEventListener("wheel", hide, { passive: true });
    view?.addEventListener("touchmove", hide, { passive: true });
    view?.addEventListener("scroll", follow, { passive: true });
    return () => {
      document.removeEventListener("selectionchange", changed);
      document.removeEventListener("keydown", escape);
      document.removeEventListener("pointerdown", press, true);
      view?.removeEventListener("wheel", hide);
      view?.removeEventListener("touchmove", hide);
      view?.removeEventListener("scroll", follow);
    };
  }, [spot, viewport, hide, offer]);

  useEffect(() => hide, [threadId, hide]);

  const quote = () => {
    if (!spot) return;
    startReply(threadId, { entryKey: spot.entryKey ?? "", quote: spot.text, fragment: true, at: spot.at });
    window.getSelection()?.removeAllRanges();
    hide();
  };

  const note = () => {
    if (!spot?.entryKey) return;
    startNote(threadId, { entryKey: spot.entryKey, quote: spot.text, fragment: true, at: spot.at });
    window.getSelection()?.removeAllRanges();
    hide();
  };

  return (
    <div
      ref={button}
      className={cn("absolute z-20 flex rounded-md bg-popover shadow-md", !spot && "pointer-events-none invisible")}
      style={spot ? { left: spot.left, top: spot.top } : { left: 0, top: 0 }}
      // Must not take the selection away before it is read.
      onPointerDown={(event) => event.preventDefault()}
      onMouseDown={(event) => event.preventDefault()}
    >
      <Button
        type="button"
        variant="outline"
        size="sm"
        className={cn((!spot || spot.entryKey) && "rounded-r-none")}
        tabIndex={spot ? 0 : -1}
        aria-hidden={!spot}
        aria-label="Quote the selection in a reply"
        onClick={quote}
      >
        <QuoteIcon /> Reply
      </Button>
      {/* Drawn while hidden too, so the spot's width calculation counts it. */}
      {(!spot || spot.entryKey) && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="-ml-px rounded-l-none"
          tabIndex={spot ? 0 : -1}
          aria-hidden={!spot}
          aria-label="Leave a note on the selection, sent with the next message"
          title="Leave a note on the selection; notes go with your next message"
          onClick={note}
        >
          <MessageSquarePlusIcon /> Note
        </Button>
      )}
    </div>
  );
}
