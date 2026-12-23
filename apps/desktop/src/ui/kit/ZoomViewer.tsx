import { MaximizeIcon, MinusIcon, PlusIcon, XIcon } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { ZOOM_STEP, fit, pan, pinch, wheelFactor, zoomAt, type Point, type Size, type View } from "../../state/diagramView";

/** WebKit's own event for a touchpad pinch on macOS; `scale` counts from the gesture's start. */
type GestureEvent = Event & { scale: number; clientX: number; clientY: number };

/** What is zoomed: the element given a size, and its natural one. */
export type Drawing = { element: HTMLElement | SVGElement; size: Size };

/**
 * A dialog of nearly the whole window that fits what it is given, zooms it with the wheel,
 * a pinch or `+`/`−`/`0`, and drags it around.
 */
export function ZoomViewer(props: {
  title: string;
  /** Beside the title. */
  note?: string;
  actions?: ReactNode;
  /** Shown in the canvas whether or not anything is drawn yet. */
  problem?: ReactNode;
  /** Changes whenever what `drawing` finds does. */
  revision: unknown;
  drawing: (holder: HTMLElement) => Drawing | null;
  close: () => void;
  children: ReactNode;
}) {
  const { close, revision } = props;
  const drawingOf = useRef(props.drawing);
  drawingOf.current = props.drawing;

  const [canvas, setCanvas] = useState<HTMLDivElement | null>(null);
  const holder = useRef<HTMLDivElement>(null);
  const content = useRef<Size | null>(null);
  const [view, setView] = useState<View | null>(null);
  // Until the user moves it, the drawing follows the window's size.
  const fitted = useRef(true);
  const pointers = useRef(new Map<number, Point>());

  const viewport = useCallback(
    (): Size => ({ width: canvas?.clientWidth ?? 0, height: canvas?.clientHeight ?? 0 }),
    [canvas],
  );

  /** From the window's coordinates to the canvas's own, which an interface zoom may scale. */
  const local = useCallback(
    (clientX: number, clientY: number): Point => {
      const box = canvas!.getBoundingClientRect();
      const ratio = box.width > 0 ? canvas!.clientWidth / box.width : 1;
      return { x: (clientX - box.left) * ratio, y: (clientY - box.top) * ratio };
    },
    [canvas],
  );

  const move = useCallback((change: (view: View, content: Size) => View) => {
    fitted.current = false;
    setView((view) => (view && content.current ? change(view, content.current) : view));
  }, []);

  const refit = useCallback(() => {
    fitted.current = true;
    if (content.current) setView(fit(content.current, viewport()));
  }, [viewport]);

  const zoom = useCallback(
    (factor: number, at?: Point) => {
      const size = viewport();
      move((view, content) => zoomAt(view, factor, at ?? { x: size.width / 2, y: size.height / 2 }, content, size));
    },
    [move, viewport],
  );

  useLayoutEffect(() => {
    const drawing = holder.current && drawingOf.current(holder.current);
    if (!canvas || !drawing) return;
    content.current = drawing.size;
    if (fitted.current) refit();
  }, [canvas, revision, refit]);

  // Sized rather than scaled by a transform, so the browser draws the vectors anew and they stay sharp.
  useLayoutEffect(() => {
    const element = holder.current && drawingOf.current(holder.current)?.element;
    if (!element || !view || !content.current) return;
    element.style.maxWidth = "none";
    element.style.width = `${content.current.width * view.scale}px`;
    element.style.height = `${content.current.height * view.scale}px`;
  }, [revision, view]);

  useEffect(() => {
    if (!canvas) return;
    const observer = new ResizeObserver(() => fitted.current && refit());
    observer.observe(canvas);
    return () => observer.disconnect();
  }, [canvas, refit]);

  // On the window and not passive: a pinch anywhere must not reach the browser's page zoom.
  useEffect(() => {
    if (!canvas) return;
    const inside = (event: Event) => event.target instanceof Node && canvas.contains(event.target);
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !inside(event)) return;
      event.preventDefault();
      const at = inside(event) ? local(event.clientX, event.clientY) : undefined;
      zoom(wheelFactor(event.deltaY, event.deltaMode, event.ctrlKey), at);
    };
    let last = 1;
    const onGesture = (event: Event) => {
      event.preventDefault();
      const { scale, clientX, clientY } = event as GestureEvent;
      // iOS sends these along with the touches, which the pointer events already follow.
      if (event.type === "gesturechange" && pointers.current.size === 0) {
        zoom(scale / last, inside(event) ? local(clientX, clientY) : undefined);
      }
      last = scale;
    };
    const options = { passive: false };
    window.addEventListener("wheel", onWheel, options);
    window.addEventListener("gesturestart", onGesture, options);
    window.addEventListener("gesturechange", onGesture, options);
    return () => {
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("gesturestart", onGesture);
      window.removeEventListener("gesturechange", onGesture);
    };
  }, [canvas, local, zoom]);

  function drag(event: React.PointerEvent) {
    const from = pointers.current.get(event.pointerId);
    if (!from) return;
    const to = local(event.clientX, event.clientY);
    const other = [...pointers.current].find(([id]) => id !== event.pointerId)?.[1];
    pointers.current.set(event.pointerId, to);
    const size = viewport();
    move((view, content) =>
      other
        ? pinch(view, [from, other], [to, other], content, size)
        : pan(view, { x: to.x - from.x, y: to.y - from.y }, content, size),
    );
  }

  const release = (event: React.PointerEvent) => pointers.current.delete(event.pointerId);

  function onKeyDown(event: React.KeyboardEvent) {
    // With Ctrl these keys are the interface zoom's.
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "+" || event.key === "=") zoom(ZOOM_STEP);
    else if (event.key === "-" || event.key === "_") zoom(1 / ZOOM_STEP);
    else if (event.key === "0") refit();
    else return;
    event.preventDefault();
  }

  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent
        showCloseButton={false}
        onKeyDown={onKeyDown}
        className="flex h-[calc(100dvh-2rem)] max-w-[calc(100%-2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-[calc(100%-2rem)]"
      >
        <div className="flex items-center gap-1 border-b py-1.5 pr-2 pl-4">
          <DialogTitle className="truncate">{props.title}</DialogTitle>
          <span className="ml-2 min-w-0 truncate text-xs text-muted-foreground">{props.note}</span>
          <span className="flex-1" />
          {props.actions}
          <Button variant="ghost" size="icon-sm" onClick={() => zoom(1 / ZOOM_STEP)} aria-label="Zoom out" title="Zoom out (−)">
            <MinusIcon />
          </Button>
          <output className="w-12 text-center text-xs text-muted-foreground tabular-nums" aria-label="Scale">
            {view ? `${Math.round(view.scale * 100)}%` : ""}
          </output>
          <Button variant="ghost" size="icon-sm" onClick={() => zoom(ZOOM_STEP)} aria-label="Zoom in" title="Zoom in (+)">
            <PlusIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" onClick={refit} aria-label="Fit to window" title="Fit to window (0)">
            <MaximizeIcon />
          </Button>
          <DialogClose render={<Button variant="ghost" size="icon-sm" aria-label="Close" title="Close (Esc)" />}>
            <XIcon />
          </DialogClose>
        </div>
        <div
          ref={setCanvas}
          data-slot="zoom-canvas"
          className="relative min-h-0 flex-1 cursor-grab touch-none overflow-hidden bg-card select-none active:cursor-grabbing"
          onPointerDown={(event) => {
            if (event.button !== 0 || pointers.current.size >= 2) return;
            event.currentTarget.setPointerCapture(event.pointerId);
            pointers.current.set(event.pointerId, local(event.clientX, event.clientY));
          }}
          onPointerMove={drag}
          onPointerUp={release}
          onPointerCancel={release}
          onLostPointerCapture={release}
          // A drawing's link would take the whole app away from itself.
          onClickCapture={(event) => event.preventDefault()}
        >
          {props.problem}
          <div
            ref={holder}
            className="absolute w-max"
            style={{ left: view?.x, top: view?.y, visibility: view ? undefined : "hidden" }}
          >
            {props.children}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
