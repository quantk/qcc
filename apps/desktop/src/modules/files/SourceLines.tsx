import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useRef, useState } from "react";

import { CodeText, clickSource, hoverSource, keySource, leaveSource } from "../../ui/kit/SourceCode";
import type { SourceSurface } from "../../ui/kit/sourceSessions";
import type { SourceDocument } from "../../ui/registry";
import { type HighlightToken, loadHighlighter } from "@/lib/highlighter";

/** Larger files are shown plain: highlighting them would stall the window. */
export const HIGHLIGHT_UP_TO = 5000;

/** Fixed so the lines can be virtualized. */
const LINE_HEIGHT = 20;

const MARKED_GUTTER = {
  background:
    "linear-gradient(color-mix(in srgb, var(--brand) 15%, transparent), color-mix(in srgb, var(--brand) 15%, transparent)), var(--background)",
};

function useTokens(lines: readonly string[], language: string | null): HighlightToken[][] | null {
  const wanted = lines.length > HIGHLIGHT_UP_TO ? null : language;
  const [loaded, setLoaded] = useState<{ language: string; highlighter: Highlighter } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    loadHighlighter(wanted)
      .then((highlighter) => {
        if (!stale && highlighter) setLoaded({ language: wanted, highlighter });
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [wanted]);
  const highlighter = loaded && loaded.language === wanted ? loaded.highlighter : null;
  return useMemo(() => (highlighter ? highlighter.tokens(lines.join("\n")) : null), [highlighter, lines]);
}

type Highlighter = NonNullable<Awaited<ReturnType<typeof loadHighlighter>>>;

/** Clicks and keys while focused go to the decorators' sessions (`ui/kit/SourceCode.tsx`). */
export function SourceLines({
  document,
  line,
  lines: marked = 1,
  opened,
  focus = false,
  surface,
}: {
  document: SourceDocument;
  line?: number;
  /** How many lines from `line` are marked. */
  lines?: number;
  opened: number;
  /** So keys go to the decorators at once. */
  focus?: boolean;
  surface: SourceSurface;
}) {
  const { id, lines, language } = document;
  const tokens = useTokens(lines, language);
  const scroller = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => LINE_HEIGHT,
    overscan: 20,
  });
  const width = String(lines.length).length;
  // Lines are positioned absolutely, so the widest sets the scroll width.
  const widest = useMemo(() => lines.reduce((most, text) => Math.max(most, text.length), 0), [lines]);
  const target = line !== undefined ? Math.min(Math.max(line, 1), lines.length) : undefined;
  const last = target !== undefined ? Math.min(target + Math.max(marked, 1) - 1, lines.length) : undefined;
  const isMarked = (number: number) => target !== undefined && last !== undefined && number >= target && number <= last;

  // Asked for again (`opened`) at the same line, it scrolls there again.
  useEffect(() => {
    if (target === undefined || last === undefined) return;
    const rows = Math.floor((scroller.current?.clientHeight ?? 0) / LINE_HEIGHT);
    // Lines that fit are centred together; more start at the top, where reading starts.
    if (last - target + 1 < rows) virtualizer.scrollToIndex(Math.floor((target + last) / 2) - 1, { align: "center" });
    else virtualizer.scrollToIndex(target - 1, { align: "start" });
    if (focus) scroller.current?.focus({ preventScroll: true });
  }, [target, last, opened, focus, virtualizer]);

  const { sessions } = surface;
  useEffect(() => {
    sessions.reveal = (_, number) => {
      const element = scroller.current;
      if (!element) return;
      const top = (number - 1) * LINE_HEIGHT;
      const shown = top >= element.scrollTop && top + LINE_HEIGHT <= element.scrollTop + element.clientHeight;
      if (!shown) virtualizer.scrollToIndex(number - 1, { align: "center" });
    };
    sessions.visible = () => {
      const element = scroller.current;
      if (!element || lines.length === 0) return null;
      const first = Math.min(Math.floor(element.scrollTop / LINE_HEIGHT) + 1, lines.length);
      const last = Math.min(Math.floor((element.scrollTop + element.clientHeight - 1) / LINE_HEIGHT) + 1, lines.length);
      return { first, last: Math.max(first, last) };
    };
    return () => {
      sessions.reveal = null;
      sessions.visible = null;
    };
  }, [sessions, virtualizer, lines.length]);

  const decorations = surface.byLine(id);
  const ruler = useMemo(() => [...decorations].filter(([, list]) => list.some((one) => one.ruler)).map(([number]) => number), [decorations]);

  return (
    <div className="relative flex min-h-0 flex-1">
      <div
        ref={scroller}
        tabIndex={0}
        onClick={(event) => clickSource(event, sessions)}
        onMouseMove={(event) => hoverSource(event, sessions)}
        onMouseLeave={() => leaveSource(sessions)}
        onKeyDown={(event) => keySource(event, sessions)}
        // The background makes the scrolled layer opaque, so Chromium scrolls it off the main thread.
        className="min-h-0 flex-1 overflow-auto bg-background font-[family-name:var(--mono)] text-[12.5px] outline-none"
      >
        <div className="relative min-w-full" style={{ height: virtualizer.getTotalSize(), width: `${widest + width + 9}ch` }}>
          {virtualizer.getVirtualItems().map((item) => {
            const number = item.index + 1;
            return (
              <div
                key={item.key}
                data-source-doc={id}
                data-source-line={number}
                className={`absolute left-0 flex w-full whitespace-pre ${isMarked(number) ? "bg-(--brand)/15" : ""}`}
                style={{ top: item.start, height: LINE_HEIGHT, lineHeight: `${LINE_HEIGHT}px` }}
              >
                <span
                  className="sticky left-0 flex-none bg-background pr-3 pl-3 text-right text-faint select-none"
                  // Opaque over code scrolled under it, and marked like the rest of its line.
                  style={{ width: `${width + 3}ch`, ...(isMarked(number) ? MARKED_GUTTER : {}) }}
                >
                  {number}
                </span>
                <span data-source-code="" className="pr-6">
                  <CodeText text={lines[item.index]!} tokens={tokens?.[item.index]} decorations={decorations.get(number)} />
                </span>
              </div>
            );
          })}
        </div>
      </div>
      {ruler.length > 0 && <Ruler lines={ruler} count={lines.length} />}
    </div>
  );
}

/** Nearby lines share one tick. */
function Ruler({ lines, count }: { lines: readonly number[]; count: number }) {
  const ticks = useMemo(() => {
    const seen = new Set<number>();
    for (const line of lines) seen.add(Math.round(((line - 0.5) / count) * 400));
    return [...seen];
  }, [lines, count]);
  return (
    <div className="pointer-events-none absolute top-0 right-0 bottom-0 w-1.5" aria-hidden>
      {ticks.map((tick) => (
        <div key={tick} className="absolute right-0 h-0.5 w-full bg-(--blue)/80" style={{ top: `${tick / 4}%` }} />
      ))}
    </div>
  );
}
