import { MaximizeIcon, MinusIcon, PlusIcon, XIcon } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { ZOOM_STEP, fit, pan, pinch, wheelFactor, zoomAt, type Point, type Size, type View } from "../../state/diagramView";
import { useDiagram } from "./useDiagram";

/** WebKit's own event for a touchpad pinch on macOS; `scale` counts from the gesture's start. */
type GestureEvent = Event & { scale: number; clientX: number; clientY: number };

export function DiagramViewer({ source, close }: { source: string; close: () => void }) {
  const rendered = useDiagram(source, 0);
  const svg = rendered && "svg" in rendered ? rendered.svg : null;
  // React writes the SVG anew whenever this object changes, losing the size set on it.
  const html = useMemo(() => ({ __html: svg ?? "" }), [svg]);

  const [canvas, setCanvas] = useState<HTMLDivElement | null>(null);
  const holder = useRef<HTMLDivElement>(null);
  const content = useRef<Size | null>(null);
  const [view, setView] = useState<View | null>(null);
  // Until the user moves the diagram, it follows the window's size.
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
    const drawing = holder.current?.querySelector("svg");
    if (!canvas || !drawing) return;
    const box = drawing.viewBox.baseVal;
    content.current = { width: box.width, height: box.height };
    if (fitted.current) refit();
  }, [canvas, html, refit]);

  // Sized rather than scaled by a transform, so the browser draws the vectors anew and they stay sharp.
  useLayoutEffect(() => {
    const drawing = holder.current?.querySelector("svg");
    if (!drawing || !view || !content.current) return;
    drawing.style.maxWidth = "none";
    drawing.style.width = `${content.current.width * view.scale}px`;
    drawing.style.height = `${content.current.height * view.scale}px`;
  }, [html, view]);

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
          <DialogTitle className="mr-auto truncate">Mermaid diagram</DialogTitle>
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
          data-slot="diagram-canvas"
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
          // A diagram's link would take the whole app away from itself.
          onClickCapture={(event) => event.preventDefault()}
        >
          {rendered && "error" in rendered && (
            <p className="p-3 text-xs text-destructive">Cannot draw the diagram: {rendered.error}</p>
          )}
          {/* Rendered by mermaid in strict mode, which sanitises the SVG it returns. */}
          <div
            ref={holder}
            className="absolute w-max [&_svg]:block"
            style={{ left: view?.x, top: view?.y, visibility: view ? undefined : "hidden" }}
            dangerouslySetInnerHTML={html}
          />
        </div>
      </DialogContent>
    </Dialog>
  );
}
