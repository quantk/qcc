// The dialog that turns a model around. The model is held and drawn by a worker, on a
// canvas handed over to it; a frame is drawn only when the view changes.

import { FileTextIcon, MaximizeIcon, MinusIcon, PlusIcon, XIcon } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { fileName } from "../../state/attachments";
import { ZOOM_STEP, wheelFactor } from "../../state/diagramView";
import { type Orbit, homeOrbit, pan, rotate, zoom } from "../../state/orbit";
import { ui, useUi } from "../registry";
import { FILE_TAB, openFile } from "./FileLinks";
import { Failure, type ModelWorker, aboutModel, loadModel, startWorker, tooLarge } from "./model3d/modelFile";
import { turns } from "./model3d/turns";

/** What an arrow key turns by, as if dragged that many pixels. */
const KEY_TURN = 24;

type State = { shown: number } | { problem: string } | null;
type Point = { x: number; y: number };

/** The worker drawing on a canvas in `holder`, and the view it draws. */
function useDrawing(threadId: string, path: string, holder: HTMLElement | null) {
  const [state, setState] = useState<State>(null);
  const view = useRef<Orbit>(homeOrbit(1));
  // Until the user moves it, the view follows the window's proportions.
  const untouched = useRef(true);
  const draw = useRef<() => void>(() => {});

  useEffect(() => {
    if (!holder) return;
    let current = true;
    let worker: ModelWorker | null = null;
    let canvas: HTMLCanvasElement | null = null;
    let observer: ResizeObserver | null = null;
    const turn = turns.take(true);
    const fail = (reason: string) => current && setState({ problem: reason });

    async function start(holder: HTMLElement) {
      const about = await aboutModel(threadId, path);
      const refused = tooLarge(about);
      if (!current) return;
      if (refused) return fail(refused);
      worker = startWorker();
      worker.onFailure(fail);
      const triangles = await loadModel(worker, threadId, path, about);
      if (!current) return;

      canvas = document.createElement("canvas");
      canvas.className = "block size-full";
      holder.append(canvas);
      const offscreen = canvas.transferControlToOffscreen();
      worker.tell({ kind: "attach", canvas: offscreen }, [offscreen]);

      // One frame on its way at a time: a slow model skips views instead of lagging behind.
      let drawing = false;
      let changed = false;
      const frame = () => {
        if (drawing) return void (changed = true);
        drawing = true;
        requestAnimationFrame(async () => {
          if (!current || !worker) return;
          changed = false;
          const width = Math.max(Math.round(holder.clientWidth * devicePixelRatio), 1);
          const height = Math.max(Math.round(holder.clientHeight * devicePixelRatio), 1);
          const drawn = worker.next("drawn");
          worker.tell({ kind: "draw", width, height, view: view.current });
          try {
            await drawn;
          } catch (error) {
            return fail((error as Failure).message);
          }
          drawing = false;
          setState({ shown: triangles });
          if (changed) frame();
        });
      };
      draw.current = frame;
      observer = new ResizeObserver(() => {
        if (untouched.current) view.current = homeOrbit(holder.clientWidth / Math.max(holder.clientHeight, 1));
        frame();
      });
      observer.observe(holder);
    }

    void turn.granted
      .then(() => current && start(holder))
      .catch((error: unknown) => fail(error instanceof Failure ? error.message : "the file cannot be read; it may be gone"));
    return () => {
      current = false;
      draw.current = () => {};
      observer?.disconnect();
      worker?.end();
      canvas?.remove();
      turn.done();
    };
  }, [threadId, path, holder]);

  const move = useCallback((change: (view: Orbit) => Orbit) => {
    untouched.current = false;
    view.current = change(view.current);
    draw.current();
  }, []);

  const reset = useCallback(() => {
    untouched.current = true;
    view.current = homeOrbit(holder ? holder.clientWidth / Math.max(holder.clientHeight, 1) : 1);
    draw.current();
  }, [holder]);

  return { state, move, reset };
}

function ModelViewer({ threadId, path, close }: { threadId: string; path: string; close: () => void }) {
  const [holder, setHolder] = useState<HTMLDivElement | null>(null);
  const { state, move, reset } = useDrawing(threadId, path, holder);
  const openable = useUi((snapshot) => snapshot.tabKinds.has(FILE_TAB));
  /** The pointers held down, and whether the first of them moves the model or turns it. */
  const pointers = useRef(new Map<number, Point>());
  const panning = useRef(false);

  // On the window and not passive: a pinch on a touchpad must not reach the page zoom.
  useEffect(() => {
    if (!holder) return;
    const onWheel = (event: WheelEvent) => {
      const inside = event.target instanceof Node && holder.contains(event.target);
      if (!event.ctrlKey && !inside) return;
      event.preventDefault();
      move((view) => zoom(view, wheelFactor(event.deltaY, event.deltaMode, event.ctrlKey)));
    };
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => window.removeEventListener("wheel", onWheel);
  }, [holder, move]);

  function drag(event: React.PointerEvent) {
    const from = pointers.current.get(event.pointerId);
    if (!from) return;
    const to = { x: event.clientX, y: event.clientY };
    const other = [...pointers.current].find(([id]) => id !== event.pointerId)?.[1];
    pointers.current.set(event.pointerId, to);
    const height = event.currentTarget.getBoundingClientRect().height;
    const dx = to.x - from.x;
    const dy = to.y - from.y;
    if (other) {
      const before = Math.hypot(from.x - other.x, from.y - other.y);
      const after = Math.hypot(to.x - other.x, to.y - other.y);
      move((view) => pan(zoom(view, after / Math.max(before, 1)), dx / 2, dy / 2, height));
    } else if (panning.current) {
      move((view) => pan(view, dx, dy, height));
    } else {
      move((view) => rotate(view, dx, dy));
    }
  }

  const release = (event: React.PointerEvent) => pointers.current.delete(event.pointerId);

  function onKeyDown(event: React.KeyboardEvent) {
    // With Ctrl these keys are the interface zoom's.
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const turned: Record<string, [number, number]> = {
      ArrowLeft: [-KEY_TURN, 0],
      ArrowRight: [KEY_TURN, 0],
      ArrowUp: [0, -KEY_TURN],
      ArrowDown: [0, KEY_TURN],
    };
    const by = turned[event.key];
    if (by) move((view) => rotate(view, ...by));
    else if (event.key === "+" || event.key === "=") move((view) => zoom(view, ZOOM_STEP));
    else if (event.key === "-" || event.key === "_") move((view) => zoom(view, 1 / ZOOM_STEP));
    else if (event.key === "0") reset();
    else return;
    event.preventDefault();
  }

  const problem = state && "problem" in state ? state.problem : null;
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent
        showCloseButton={false}
        onKeyDown={onKeyDown}
        className="flex h-[calc(100dvh-2rem)] max-w-[calc(100%-2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-[calc(100%-2rem)]"
      >
        <div className="flex items-center gap-1 border-b py-1.5 pr-2 pl-4">
          <DialogTitle className="truncate leading-normal">{fileName(path)}</DialogTitle>
          <span className="ml-2 min-w-0 truncate text-xs text-muted-foreground">
            {state && "shown" in state ? `${state.shown.toLocaleString("en-US")} triangles · ` : ""}
            Drag to turn, Shift-drag to move, scroll to zoom
          </span>
          <span className="flex-1" />
          {openable && (
            <Button
              variant="ghost"
              size="sm"
              title={`Open ${path}`}
              onClick={() => {
                close();
                openFile(threadId, { path });
              }}
            >
              <FileTextIcon /> Open file
            </Button>
          )}
          <Button variant="ghost" size="icon-sm" onClick={() => move((view) => zoom(view, 1 / ZOOM_STEP))} aria-label="Zoom out" title="Zoom out (−)">
            <MinusIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" onClick={() => move((view) => zoom(view, ZOOM_STEP))} aria-label="Zoom in" title="Zoom in (+)">
            <PlusIcon />
          </Button>
          <Button variant="ghost" size="icon-sm" onClick={reset} aria-label="Reset the view" title="Reset the view (0)">
            <MaximizeIcon />
          </Button>
          <DialogClose render={<Button variant="ghost" size="icon-sm" aria-label="Close" title="Close (Esc)" />}>
            <XIcon />
          </DialogClose>
        </div>
        <div className="relative min-h-0 flex-1 bg-card">
          <div
            ref={setHolder}
            data-slot="model-canvas"
            className="absolute inset-0 cursor-grab touch-none select-none active:cursor-grabbing"
            onPointerDown={(event) => {
              if (pointers.current.size >= 2) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              if (pointers.current.size === 0) panning.current = event.button !== 0 || event.shiftKey;
              pointers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
            }}
            onPointerMove={drag}
            onPointerUp={release}
            onPointerCancel={release}
            onLostPointerCapture={release}
            onContextMenu={(event) => event.preventDefault()}
          />
          {!(state && "shown" in state) && (
            <p className="pointer-events-none absolute inset-0 flex items-center justify-center p-6 text-sm text-muted-foreground">
              {problem ? `Model not shown: ${problem}.` : "Reading the model…"}
            </p>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

export function showModel(threadId: string, path: string): void {
  ui.showDialog(({ close }) => <ModelViewer threadId={threadId} path={path} close={close} />);
}
