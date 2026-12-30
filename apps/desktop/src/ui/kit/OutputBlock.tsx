// What a command printed, while it runs and after: a low box that scrolls inside and stays
// at the end, where the news is.
import { ArrowDownIcon, CheckIcon, CopyIcon } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { type Printed, countLines, lastLine, settledLines, shownOutput, withoutEscapes } from "../../state/liveOutput";
import { store } from "../../state/store";
import { hasThreadId } from "../../state/threadRefs";
import { copyText } from "../../util/clipboard";
import { type OutputRest, OutputState } from "./OutputRest";
import { linkThreadIds } from "./ThreadRef";
import { Button } from "@/components/ui/button";
import { CodeBlock, CodeBlockContent, CodeBlockFooter, CodeBlockLine } from "@/components/ui/code-block";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { cn } from "@/lib/utils";

const AT_END = 8;

let lastWheel = 0;
if (typeof window !== "undefined") {
  window.addEventListener("wheel", (event) => (lastWheel = event.timeStamp), { passive: true, capture: true });
}
const WHEEL_REST_MS = 250;

/**
 * Whether the reader went into the box on purpose. Until then it does not scroll by the wheel,
 * so a timeline scrolled past it does not stop when the box comes under the pointer.
 */
function useEntered() {
  const [entered, setEntered] = useState(false);
  const at = useRef<{ x: number; y: number } | null>(null);
  return {
    entered,
    handlers: {
      onPointerMove: (event: React.PointerEvent) => {
        if (entered || event.pointerType === "touch") return;
        // Something scrolled under a still pointer is told as a move to the same place.
        const before = at.current;
        at.current = { x: event.screenX, y: event.screenY };
        const moved = before !== null && (before.x !== event.screenX || before.y !== event.screenY);
        if (moved && event.timeStamp - lastWheel > WHEEL_REST_MS) setEntered(true);
      },
      onPointerLeave: () => {
        at.current = null;
        setEntered(false);
      },
      onPointerDown: () => setEntered(true),
      onFocus: () => setEntered(true),
      onBlur: () => setEntered(false),
    },
  };
}

/** `read`: gives the text, where the block has only a part of it. */
function CopyOutput({ text, read }: { text: string; read?: () => Promise<string | null> }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  const copy = async () => {
    const whole = read ? await read() : text;
    if (whole === null) store().notify("Could not read the whole output to copy it");
    else if (await copyText(withoutEscapes(settledLines(whole)))) setCopied(true);
    else store().notify("Could not copy to the clipboard");
  };
  return (
    <Button variant="ghost" size="xs" className="-mr-1.5 ml-auto text-muted-foreground" onClick={() => void copy()}>
      {copied ? <CheckIcon /> : <CopyIcon />}
      {copied ? "Copied" : "Copy"}
    </Button>
  );
}

/** `rest`: `output` is an excerpt, and this is known of the whole. */
export function OutputBlock(props: { output: Printed; live: boolean; failed?: boolean; rest?: OutputRest | null }) {
  const { output, live, rest } = props;
  // While the reader looks at earlier lines, those stay as they were: neither the lines
  // that arrive nor the ones let go at the start move what is being read.
  const [held, setHeld] = useState<Printed | null>(null);
  const latest = useMemo(() => shownOutput(output), [output]);
  const shown = useMemo(() => (held ? shownOutput(held) : latest), [held, latest]);
  const news = held ? Math.max(0, latest.lines - shown.lines) : 0;
  const highlighted = useHighlightedCode(shown.text, "ansi");
  const lines = useMemo(() => (hasThreadId(shown.text) ? highlighted.map(linkThreadIds) : highlighted), [shown.text, highlighted]);

  const box = useRef<HTMLPreElement>(null);
  const { entered, handlers } = useEntered();
  useLayoutEffect(() => {
    if (!held && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [held, lines]);

  const scrolled = () => {
    const element = box.current;
    if (!element) return;
    const atEnd = element.scrollHeight - element.clientHeight - element.scrollTop <= AT_END;
    // An excerpt is not held: the whole output takes its place.
    if (atEnd || rest) setHeld(null);
    else setHeld((known) => known ?? output);
  };
  // The timeline keeps following its end while only the box is scrolled.
  const wheel = (event: React.WheelEvent) => {
    const element = box.current;
    if (!element || !entered) return;
    const room = event.deltaY < 0 ? element.scrollTop : element.scrollHeight - element.clientHeight - element.scrollTop;
    if (room > 1) event.stopPropagation();
  };

  return (
    <CodeBlock size="sm" variant={props.failed ? "destructive" : "default"} data-live={live || undefined}>
      <CodeBlockContent
        ref={box}
        wrap
        aria-label="Output"
        className={cn("max-h-[180px] scrollbar-gutter-stable", entered ? "overflow-y-auto" : "overflow-y-hidden pointer-coarse:overflow-y-auto")}
        onScroll={scrolled}
        onWheel={wheel}
        {...handlers}
      >
        {shown.before > 0 && (
          <CodeBlockLine className="text-muted-foreground select-none">… {countLines(shown.before)} before</CodeBlockLine>
        )}
        {lines.map((line, index) => (
          <CodeBlockLine key={shown.before + index}>{line}</CodeBlockLine>
        ))}
      </CodeBlockContent>
      {news > 0 && (
        <Button
          variant="outline"
          size="xs"
          className="absolute right-3 bottom-9 rounded-full bg-popover shadow-sm"
          onClick={() => setHeld(null)}
        >
          <ArrowDownIcon /> {countLines(news).replace(" ", " new ")}
        </Button>
      )}
      <CodeBlockFooter className="border-t px-2.5 py-0.5! font-sans text-xs">
        <span className="tabular-nums">
          {live && "Live · "}
          {countLines(rest?.lines ?? latest.lines)}
        </span>
        {rest && <OutputState rest={rest} />}
        <CopyOutput text={output.text} read={rest?.read} />
      </CodeBlockFooter>
    </CodeBlock>
  );
}

/** Under the folded line of a running command. */
export function LastLine({ text }: { text: string }): ReactNode {
  return <Glimpse words={useMemo(() => lastLine(text), [text])} />;
}

/** Under the folded line of a step: the last thing it has to show. */
export function Glimpse({ words }: { words: string | null }): ReactNode {
  if (words === null) return null;
  return (
    <div
      data-slot="last-line"
      className="-mt-1 truncate pl-6 font-mono text-(length:--timeline-mono-text) text-faint"
    >
      {words}
    </div>
  );
}
