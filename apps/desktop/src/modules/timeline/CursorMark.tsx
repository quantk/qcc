// How the Vim mode's cursor looks: a bar in the margin beside the block, and a sentence painted.
// Only the row it is in measures anything.

import { type CSSProperties, createContext, memo, useContext, useLayoutEffect, useRef, useSyncExternalStore } from "react";

import type { Spot } from "../../state/timelineCursor";
import { drawnBlocks, rangeIn, rectOf, sentencesIn } from "./replyDom";
import { cn } from "@/lib/utils";

export const TRIGGER = '[data-slot="trace-collapsible-trigger"]';
/** The user's own message stands at the right, and so does its bar. */
const BUBBLE = '[data-slot="bubble"][data-align="end"], [data-slot="message"][data-align="end"]';
const SENTENCE = "qcc-sentence";
const COPIED = "qcc-copied";
const COPIED_MS = 250;

/** `end`: not put there by the user, but where the timeline ends. */
export type Marked = Spot & { end: boolean };

export class Mark {
  private listeners = new Set<() => void>();
  at: Marked | null = null;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  set(at: Marked | null) {
    const now = this.at;
    if (now === at || (now && at && now.key === at.key && now.block === at.block && now.sentence === at.sentence && now.end === at.end)) return;
    this.at = at;
    for (const listener of this.listeners) listener();
  }
}

const MarkContext = createContext<Mark | null>(null);
export const CursorMarks = MarkContext.Provider;

const never = () => () => {};

function paint(name: string, range: Range | null): void {
  if (typeof Highlight === "undefined" || !("highlights" in CSS)) return;
  if (range) CSS.highlights.set(name, new Highlight(range));
  else CSS.highlights.delete(name);
}

let fading: ReturnType<typeof setTimeout> | undefined;

/** What was copied lights up for a moment, as Vim users have it. */
export function flash(range: Range | null): void {
  clearTimeout(fading);
  paint(COPIED, range);
  fading = setTimeout(() => paint(COPIED, null), COPIED_MS);
}

/** Stands beside the block it is drawn in, which must be positioned. `heading`: beside the line that folds it. */
export const CursorMark = memo(function CursorMark(props: { at: string; heading?: boolean; step?: boolean }) {
  const { at } = props;
  const mark = useContext(MarkContext);
  const here = useSyncExternalStore(mark?.subscribe ?? never, () => (mark?.at?.key === at ? mark.at : null));
  return here && <Bar spot={here} heading={props.heading} step={props.step} />;
});

function Bar({ spot, heading, step }: { spot: Marked; heading?: boolean; step?: boolean }) {
  const bar = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = bar.current!;
    const frame = element.parentElement!;
    const place = () => {
      const origin = frame.getBoundingClientRect();
      const bubble = step ? null : frame.querySelector(BUBBLE);
      const blocks = step || bubble ? null : drawnBlocks(frame);
      const block = blocks?.[Math.min(spot.block, blocks.length - 1)];
      const { top, height } = block ? rectOf(block) : ((heading ? frame.querySelector(TRIGGER) : bubble) ?? frame).getBoundingClientRect();
      element.style.top = `${top - origin.top}px`;
      element.style.height = `${height}px`;
      element.toggleAttribute("data-right", bubble !== null);
      const beside = !bubble && [...frame.querySelectorAll("[data-note-margin]")].some((note) => {
        const box = note.getBoundingClientRect();
        return box.top < top + height && box.bottom > top;
      });
      element.toggleAttribute("data-beside", beside);
      const { words, spans } = block && spot.sentence !== null ? sentencesIn(block) : { words: null, spans: [] };
      const span = spot.sentence === null ? undefined : spans[spot.sentence];
      paint(SENTENCE, words && span ? rangeIn(words, span) : null);
    };
    place();
    const resized = new ResizeObserver(place);
    resized.observe(frame);
    // Code is colored after it is drawn, in new nodes that take a range on the old ones with them.
    const redrawn = new MutationObserver((changes) => changes.some(({ target }) => target !== frame) && place());
    redrawn.observe(frame, { childList: true, subtree: true });
    return () => {
      resized.disconnect();
      redrawn.disconnect();
      paint(SENTENCE, null);
    };
  }, [spot, heading, step]);
  return (
    <div
      ref={bar}
      aria-hidden
      data-cursor
      style={{ "--away": step ? "-9px" : "-13px" } as CSSProperties}
      className={cn(
        "pointer-events-none absolute left-(--away) w-[3px] rounded-full bg-muted-foreground/35 data-beside:left-[-6px] in-data-[key-zone=main]:bg-primary data-right:right-(--away) data-right:left-auto",
        // While a message is written, only a place the user has chosen is worth showing.
        spot.end && "hidden in-[[data-key-zone]]:block",
      )}
    />
  );
}
