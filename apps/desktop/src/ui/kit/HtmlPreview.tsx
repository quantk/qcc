import { CodeIcon, EyeIcon, Maximize2Icon } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";

import {
  PREVIEW_SANDBOX,
  PREVIEW_WIDTHS,
  type PreviewWidth,
  STREAM_INTERVAL_MS,
  previewScale,
  throttleWait,
} from "../../state/htmlPreview";
import { FRAME_SHELL, isFrameShell, morphPage } from "../../state/previewFrame";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { CopyButton } from "./CopyButton";
import { useHighlightedCode } from "@/hooks/use-highlighted-code";
import { cn } from "@/lib/utils";

/** Tall enough for a screen of a mockup; the rest scrolls, and the full view shows it whole. */
const MAX_HEIGHT = 560;

/** How near the bottom still counts as reading the end, which a growing page keeps in view. */
const BOTTOM_SLACK_PX = 24;

function useThrottled<T>(value: T, interval: number): T {
  const [shown, setShown] = useState(value);
  const shownAt = useRef<number | null>(null);
  useEffect(() => {
    const show = () => {
      shownAt.current = performance.now();
      setShown(value);
    };
    const wait = throttleWait(shownAt.current, performance.now(), interval);
    if (wait === 0) {
      show();
      return;
    }
    const timer = setTimeout(show, wait);
    return () => clearTimeout(timer);
  }, [value, interval]);
  return shown;
}

export function useWidth(element: React.RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const node = element.current;
    if (!node) return;
    const observer = new ResizeObserver(() => setWidth(node.clientWidth));
    observer.observe(node);
    return () => observer.disconnect();
  }, [element]);
  return width;
}

function pageHeight(doc: Document): number {
  return Math.ceil(Math.max(doc.documentElement.getBoundingClientRect().height, doc.body?.scrollHeight ?? 0));
}

function isElement(target: EventTarget | null): target is Element {
  return target !== null && "closest" in target;
}

function atBottom(scroller: Element): boolean {
  return scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - BOTTOM_SLACK_PX;
}

/**
 * The frame's document once it holds the shell. The page has no scripts, so the app
 * follows its height and stops its links from outside, once per document.
 */
function useShell(frame: React.RefObject<HTMLIFrameElement | null>) {
  const [doc, setDoc] = useState<Document | null>(null);
  const [height, setHeight] = useState<number | null>(null);
  useEffect(() => {
    const iframe = frame.current;
    if (!iframe) return;
    let release = () => {};
    const attach = () => {
      release();
      const shell = iframe.contentDocument;
      if (!isFrameShell(shell)) {
        // Something took the frame elsewhere: it starts over from the shell.
        setDoc(null);
        iframe.srcdoc = FRAME_SHELL;
        return;
      }
      const stopLink = (event: Event) => {
        if (isElement(event.target) && event.target.closest("a, area")) event.preventDefault();
      };
      shell.addEventListener("click", stopLink, true);
      shell.addEventListener("auxclick", stopLink, true);
      const observer = new ResizeObserver(() => setHeight(pageHeight(shell)));
      observer.observe(shell.documentElement);
      observer.observe(shell.body);
      setDoc(shell);
      release = () => {
        observer.disconnect();
        shell.removeEventListener("click", stopLink, true);
        shell.removeEventListener("auxclick", stopLink, true);
      };
    };
    iframe.addEventListener("load", attach);
    // Before the shell loads, the frame holds an empty document of its own.
    if (isFrameShell(iframe.contentDocument) && iframe.contentDocument.readyState === "complete") attach();
    return () => {
      iframe.removeEventListener("load", attach);
      release();
    };
  }, [frame]);
  return { doc, height };
}

/**
 * `fill`: the frame takes its box's height and scrolls inside; otherwise it is as tall as
 * the page up to a limit, past which the box scrolls. `follow`: while the page grows, a
 * reader at its bottom stays there.
 */
function PreviewFrame(props: { html: string; title: string; width: PreviewWidth; fill?: boolean; follow?: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const columnWidth = useWidth(box);
  const { doc, height: contentHeight } = useShell(frame);
  const [boxHeight, setBoxHeight] = useState(0);
  useEffect(() => {
    const node = box.current;
    if (!props.fill || !node) return;
    const observer = new ResizeObserver(() => setBoxHeight(node.clientHeight));
    observer.observe(node);
    return () => observer.disconnect();
  }, [props.fill]);

  const drawn = useRef<Document | null>(null);
  const followBox = useRef(false);
  const { fill, follow } = props;
  useEffect(() => {
    if (!doc) return;
    const first = drawn.current !== doc;
    const scroller = fill ? doc.scrollingElement : box.current;
    const keepBottom = !!follow && !first && !!scroller && atBottom(scroller);
    // The first page of a frame is there at once; only what comes after it enters.
    morphPage(doc, props.html, !first);
    drawn.current = doc;
    if (!keepBottom || !scroller) return;
    // The box grows only once the frame reports its new height.
    if (fill) scroller.scrollTop = scroller.scrollHeight;
    else followBox.current = true;
  }, [doc, props.html, fill, follow]);
  useEffect(() => {
    const node = box.current;
    if (!followBox.current || !node) return;
    followBox.current = false;
    node.scrollTop = node.scrollHeight;
  }, [contentHeight]);

  const pagePx = PREVIEW_WIDTHS.find((preset) => preset.id === props.width)?.px ?? null;
  const scale = previewScale(pagePx, columnWidth);
  const frameHeight = props.fill ? boxHeight / scale : (contentHeight ?? 150);

  return (
    <div
      ref={box}
      className={cn(
        "overflow-x-hidden bg-muted",
        // A scrollbar coming and going would change the scale, and with it the height.
        props.fill ? "min-h-0 flex-1 overflow-y-hidden" : "overflow-y-auto [scrollbar-gutter:stable]",
      )}
      style={props.fill ? undefined : { maxHeight: MAX_HEIGHT }}
    >
      <div
        className="mx-auto overflow-hidden"
        style={{
          width: pagePx === null ? "100%" : pagePx * scale,
          height: frameHeight * scale,
        }}
      >
        <iframe
          ref={frame}
          title={props.title}
          sandbox={PREVIEW_SANDBOX}
          referrerPolicy="no-referrer"
          srcDoc={FRAME_SHELL}
          // A page's canvas is white, as in a browser, whatever the app's theme.
          className="block origin-top-left border-0 bg-white"
          style={{
            width: pagePx ?? "100%",
            height: frameHeight,
            transform: scale === 1 ? undefined : `scale(${scale})`,
            colorScheme: "light",
          }}
        />
      </div>
    </div>
  );
}

const SEGMENT =
  "h-5 px-2 text-xs text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground";

export function Segmented<T extends string>(props: {
  label: string;
  value: T;
  options: { id: T; label: ReactNode; title?: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <span className="flex flex-none items-center rounded-md border bg-background p-0.5" role="group" aria-label={props.label}>
      {props.options.map((option) => (
        <Button
          key={option.id}
          variant="ghost"
          size="xs"
          aria-pressed={option.id === props.value}
          title={option.title}
          className={SEGMENT}
          onClick={() => props.onChange(option.id)}
        >
          {option.label}
        </Button>
      ))}
    </span>
  );
}

const WIDTH_OPTIONS = PREVIEW_WIDTHS.map((preset) => ({
  id: preset.id,
  label: preset.label,
  title: preset.px === null ? "As wide as the view" : `${preset.px} px wide`,
}));

function WidthPicker(props: { value: PreviewWidth; onChange: (value: PreviewWidth) => void }) {
  return <Segmented label="Page width" value={props.value} options={WIDTH_OPTIONS} onChange={props.onChange} />;
}

/**
 * An HTML page drawn in a sandboxed frame: its scripts never run, it reaches neither the
 * network nor the app, and its links go nowhere. `start` goes first in its bar. New text
 * reshapes the page in place, so a page an agent is still writing grows without flicker.
 */
export function HtmlPreview(props: { html: string; title: string; fill?: boolean; follow?: boolean; start?: ReactNode }) {
  const html = useThrottled(props.html, STREAM_INTERVAL_MS);
  const [width, setWidth] = useState<PreviewWidth>("fit");
  const [full, setFull] = useState(false);
  return (
    <div className={cn("flex flex-col", props.fill && "min-h-0 flex-1")}>
      <div className="flex flex-none items-center gap-1.5 border-b px-3 py-1 text-xs text-muted-foreground">
        {props.start}
        <span className="flex-1" />
        <WidthPicker value={width} onChange={setWidth} />
        <Button variant="ghost" size="icon-xs" title="Show full screen" onClick={() => setFull(true)}>
          <Maximize2Icon />
        </Button>
      </div>
      <PreviewFrame html={html} title={props.title} width={width} fill={props.fill} follow={props.follow} />
      <Dialog open={full} onOpenChange={setFull}>
        <DialogContent className="flex h-[92vh] w-[95vw] max-w-[95vw] flex-col gap-2 p-3 sm:max-w-[95vw]">
          <div className="flex flex-none items-center gap-2 pr-8">
            <DialogTitle className="min-w-0 truncate text-sm">{props.title}</DialogTitle>
            <span className="flex-1" />
            <WidthPicker value={width} onChange={setWidth} />
          </div>
          <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-md border">
            <PreviewFrame html={html} title={props.title} width={width} fill follow={props.follow} />
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

type BlockView = "preview" | "code";

const BLOCK_VIEWS = [
  { id: "preview" as const, label: <><EyeIcon /> Preview</> },
  { id: "code" as const, label: <><CodeIcon /> Code</> },
];

function HighlightedHtml({ source }: { source: string }) {
  const lines = useHighlightedCode(source, "html");
  return (
    <pre className="m-0 overflow-x-auto rounded-none border-0 bg-transparent">
      <code>
        {lines.map((line, index) => (
          <span key={index}>
            {line}
            {index < lines.length - 1 && "\n"}
          </span>
        ))}
      </code>
    </pre>
  );
}

/** An ```html block of a message: the page it describes, or its code. */
export function HtmlBlock(props: { source: string; preview: boolean }) {
  // Until chosen, it follows the text, which may not show it is a page in its first pieces.
  const [chosen, setView] = useState<BlockView | null>(null);
  const view = chosen ?? (props.preview ? "preview" : "code");
  const switcher = (
    <>
      <span>HTML</span>
      <Segmented label="Show" value={view} options={BLOCK_VIEWS} onChange={setView} />
      <CopyButton text={props.source} label="Copy the code" />
    </>
  );
  return (
    <figure className="my-2 overflow-hidden rounded-lg border">
      {view === "preview" ? (
        <HtmlPreview html={props.source} title="HTML preview" follow start={switcher} />
      ) : (
        <>
          <div className="flex items-center gap-1.5 border-b px-3 py-1 text-xs text-muted-foreground">{switcher}</div>
          <HighlightedHtml source={props.source} />
        </>
      )}
    </figure>
  );
}
