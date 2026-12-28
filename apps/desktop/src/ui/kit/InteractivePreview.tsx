import { Maximize2Icon, MessageSquareQuoteIcon, PlayIcon, SquareIcon, XIcon } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { backend } from "../../api/backend";
import { focusComposer, insertIntoComposer } from "../../state/composerInput";
import { type PreviewWidth, STREAM_INTERVAL_MS } from "../../state/htmlPreview";
import {
  MOCKUP_SANDBOX,
  type MockupValues,
  floodGuard,
  mockupAddress,
  mockupPage,
  mockupScripts,
  mockupTitle,
  readMockupMessage,
  valueLines,
  valuesMessage,
} from "../../state/mockup";
import { useFileScope } from "./FileLinks";
import { FrameBox, PAGE_FRAME, PreviewFrame, WidthPicker, useThrottled } from "./HtmlPreview";
import { useKeepInPlace } from "./KeepInPlace";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const DESKTOP = backend !== null;
const SCRIPTS = mockupScripts(DESKTOP, navigator.userAgent);
const TITLE = "Interactive HTML preview";

/** What the page last reported; `refused` is something that cannot be passed on. */
type Reported = MockupValues | "refused" | null;

type Kept = { reported: Reported; wanted: boolean };

/**
 * By thread and page. Like drafts, they belong to the window: they survive the reply being
 * scrolled out and switching threads, not a restart.
 */
const kept = new Map<string, Kept>();

type LiveProps = {
  html: string;
  saved: MockupValues;
  width: PreviewWidth;
  fill: boolean;
  /** The page has been laid out. */
  onDrawn: () => void;
  onValues: (values: Reported) => void;
  /** It may not go on, and why. */
  onEnd: (reason: string) => void;
  /** Esc was pressed in the page, where the app does not hear it. */
  onEscape: () => void;
};

/** The page with its scripts running. All it can do is post messages, which are read here. */
function LiveFrame(props: LiveProps) {
  const box = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const [address] = useState(() => mockupAddress(DESKTOP));
  const [height, setHeight] = useState<number | null>(null);
  const latest = useRef(props);
  latest.current = props;

  useEffect(() => {
    const flooded = floodGuard();
    let given = false;
    let ended = false;
    const end = (reason: string) => {
      ended = true;
      latest.current.onEnd(reason);
    };
    const onMessage = (event: MessageEvent) => {
      const page = frame.current?.contentWindow;
      if (ended || !page || event.source !== page) return;
      if (flooded(performance.now())) return end("Stopped: the page sent messages without end.");
      const message = readMockupMessage(event.data);
      if (message?.kind === "ready") {
        // Only a frame loaded anew says it again, and the page is no longer the one shown.
        if (given) return end("Stopped: the page tried to leave.");
        given = true;
        const { html, saved } = latest.current;
        // The frame's origin is opaque, which no target but "*" matches.
        page.postMessage({ html: mockupPage(html), saved }, "*");
      } else if (message?.kind === "height") {
        setHeight(message.height);
        latest.current.onDrawn();
      } else if (message?.kind === "values") {
        latest.current.onValues(message.values ?? "refused");
      } else if (message?.kind === "escape") {
        latest.current.onEscape();
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, []);

  return (
    <FrameBox box={box} width={props.width} fill={props.fill} contentHeight={height}>
      {(style) => (
        <iframe
          ref={frame}
          title={TITLE}
          sandbox={MOCKUP_SANDBOX}
          referrerPolicy="no-referrer"
          src={address}
          className={PAGE_FRAME}
          style={style}
        />
      )}
    </FrameBox>
  );
}

function emptyText(reported: Reported, running: boolean, ended: string | null): string {
  if (SCRIPTS === "never") {
    return "Its controls do not work here: this browser cannot keep the page's scripts off the network. Open the thread in the desktop app or in Chrome 152 or later.";
  }
  if (ended !== null) return ended;
  if (!running) return "The page is not running.";
  return reported === "refused" ? "The page reported values that cannot be sent." : "The page has reported no values yet.";
}

/** The values the page reported, exactly as they go into the message, and the button that puts them there. */
function ValuesBar(props: { reported: Reported; empty: string; add?: (values: MockupValues) => void }) {
  const { reported, add } = props;
  const values = reported === "refused" ? null : reported;
  return (
    <div className="flex flex-none items-start gap-3 border-t px-3 py-2 text-xs">
      {values ? (
        <ul aria-label="Values to send" className="m-0 flex max-h-24 min-w-0 flex-1 list-none flex-wrap gap-x-4 gap-y-1 overflow-y-auto p-0 py-1 font-mono wrap-anywhere">
          {valueLines(values).map((line, index) => (
            <li key={index} className="m-0">
              {line}
            </li>
          ))}
        </ul>
      ) : (
        <p className="m-0 min-w-0 flex-1 py-1 text-muted-foreground">{props.empty}</p>
      )}
      {add && (
        <Button
          variant="outline"
          size="xs"
          title="Put these values into your message; you send it yourself"
          disabled={!values}
          onClick={() => values && add(values)}
        >
          <MessageSquareQuoteIcon /> Add to message
        </Button>
      )}
    </div>
  );
}

/**
 * An ```html interactive block. While it is `pending`, it grows as any other page; then its
 * scripts start in a frame that reaches neither the app nor the network, and what they report
 * waits for the user under the page. Full screen is the same frame in the top layer, as a frame
 * that is moved or made again loses its state.
 */
export function InteractivePreview({ html, pending, start }: { html: string; pending: boolean; start: ReactNode }) {
  const thread = useFileScope()?.threadId;
  const shown = useThrottled(html, STREAM_INTERVAL_MS);
  const [width, setWidth] = useState<PreviewWidth>("fit");
  const key = `${thread ?? ""}\u0000${html}`;
  const [{ reported, wanted }, setState] = useState<Kept>(() => kept.get(key) ?? { reported: null, wanted: SCRIPTS === "auto" });
  const change = (next: Kept) => {
    kept.set(key, next);
    setState(next);
  };
  const [ended, setEnded] = useState<string | null>(null);
  const [drawn, setDrawn] = useState(false);
  const running = !pending && wanted && SCRIPTS !== "never";
  const title = useMemo(() => (pending ? "" : mockupTitle(html)), [pending, html]);

  const place = useRef<HTMLDivElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const keep = useKeepInPlace();
  /** Full screen, and how much room to hold in the timeline meanwhile. */
  const [full, setFull] = useState<{ room: number } | null>(null);
  useLayoutEffect(() => {
    if (full) dialog.current?.showModal();
  }, [full]);

  const run = () => {
    setEnded(null);
    change({ reported, wanted: true });
  };
  /** Values of a page stopped for what it did are not to be trusted. */
  const stop = (reason: string | null) => {
    setEnded(reason);
    change({ reported: reason === null ? reported : null, wanted: false });
    setDrawn(false);
  };
  const add = (values: MockupValues) => {
    if (!thread) return;
    // First, as closing gives the focus back to where it was.
    dialog.current?.close();
    insertIntoComposer(thread, valuesMessage(title, values));
    focusComposer(thread);
  };

  return (
    <div ref={place} style={full ? { height: full.room } : undefined}>
      <dialog
        ref={dialog}
        role={full ? "dialog" : "group"}
        aria-label={title || TITLE}
        onClose={() => setFull(null)}
        onClick={(event) => full && event.target === dialog.current && dialog.current.close()}
        className={cn(
          "flex max-w-none flex-col p-0 text-inherit",
          full
            ? "m-auto h-[92dvh] max-h-none w-[95vw] overflow-hidden rounded-sheet border bg-popover backdrop:bg-black/20"
            : "static m-0 w-full border-0 bg-transparent",
        )}
      >
        <div className="flex flex-none flex-wrap items-center gap-1.5 border-b px-3 py-1 text-xs text-muted-foreground">
          {start}
          <span className="flex-1" />
          {running ? (
            <Button variant="ghost" size="icon-xs" title="Stop the page's scripts" onClick={() => stop(null)}>
              <SquareIcon />
            </Button>
          ) : (
            !pending &&
            SCRIPTS !== "never" && (
              <Button variant="outline" size="xs" title="Run the page's scripts" onClick={run}>
                <PlayIcon /> Run
              </Button>
            )
          )}
          <WidthPicker value={width} onChange={setWidth} />
          {full ? (
            <Button variant="ghost" size="icon-xs" title="Close full screen" onClick={() => dialog.current?.close()}>
              <XIcon />
            </Button>
          ) : (
            <Button
              variant="ghost"
              size="icon-xs"
              title="Show full screen"
              onClick={() => {
                keep(place.current);
                setFull({ room: place.current?.offsetHeight ?? 0 });
              }}
            >
              <Maximize2Icon />
            </Button>
          )}
        </div>
        <div className={cn("relative flex flex-col", full && "min-h-0 flex-1")}>
          {/* Stays until the page with scripts is laid out, so that nothing flickers. */}
          {!(running && drawn) && <PreviewFrame html={shown} title={TITLE} width={width} fill={full !== null} follow />}
          {running && (
            <div className={drawn ? "contents" : "pointer-events-none absolute inset-0 overflow-hidden opacity-0"}>
              <LiveFrame
                html={html}
                saved={typeof reported === "object" && reported !== null ? reported : {}}
                width={width}
                fill={full !== null}
                onDrawn={() => setDrawn(true)}
                onValues={(values) => change({ reported: values, wanted })}
                onEnd={stop}
                onEscape={() => dialog.current?.matches(":modal") && dialog.current.close()}
              />
            </div>
          )}
        </div>
        {!pending && <ValuesBar reported={reported} empty={emptyText(reported, running, ended)} add={thread && SCRIPTS !== "never" ? add : undefined} />}
      </dialog>
    </div>
  );
}
