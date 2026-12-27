// Picking an element of the page: a sheet over the page takes the mouse, asks the page what is
// under it and draws the marks itself, so nothing is put into the page and it sees no events.

import { type KeyboardEvent, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from "react";

import { type Box, type Inspected, pageOf } from "../../api/browser";
import { type Fitted, type PageId, type Rect, type Room, pageRef, placeNote } from "../../state/browser";
import type { NotePicture } from "../../state/notes";
import { toThreadPath } from "../../state/filePaths";
import { store } from "../../state/store";
import { addPageCard } from "../../state/threadNotes";
import { baseName } from "../../util/format";
import { takePicture } from "./capture";
import { setTools } from "./pages";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";

/** Taken at the click, before the page moves on; the note may take a while to write. */
type Picked = { element: Inspected; source: Promise<string | null>; picture: Promise<NotePicture | null> };

function inRoom(box: Box, fitted: Fitted): Rect {
  const width = fitted.width * fitted.scale;
  const height = fitted.height * fitted.scale;
  return {
    left: fitted.left + box.x * width,
    top: fitted.top + box.y * height,
    width: box.width * width,
    height: box.height * height,
  };
}

/** The part of a box that is in view, which is all a picture can show. */
function inView({ x, y, width, height }: Box): Box {
  const left = Math.max(0, x);
  const top = Math.max(0, y);
  return { x: left, y: top, width: Math.min(1, x + width) - left, height: Math.min(1, y + height) - top };
}

/** Only a file that is there: the build's name for it may count from another folder. */
async function knownSource(threadId: string, named: string | null): Promise<string | null> {
  const thread = store().getState().threads[threadId];
  if (!named || !thread) return null;
  const roots = { cwd: thread.cwd, source: thread.environment?.source_dir ?? null };
  const absolute = named.startsWith("/") ? toThreadPath(named, roots) : null;
  const paths = [absolute, toThreadPath(named.replace(/^\/+/, ""), roots)].filter(
    (path): path is string => path !== null && !path.startsWith("/"),
  );
  if (paths.length === 0) return null;
  const { found } = await store().api.call("thread.stat", { thread_id: threadId, paths: [...new Set(paths)] });
  return found.find((file) => !file.dir)?.path ?? null;
}

export function Picker(props: { id: PageId; url: string; fitted: Fitted; room: Room }) {
  const { id, url, fitted, room } = props;
  const ref = pageRef(id);
  const { thread, page: tab } = ref;
  const [under, setUnder] = useState<Inspected | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const sheet = useRef<HTMLDivElement>(null);
  // One question at a time; what comes meanwhile is asked after it, only the latest.
  const asking = useRef(false);
  const next = useRef<{ x: number; y: number } | null>(null);

  // The focus may be in the page, which would keep Escape to itself.
  useEffect(() => sheet.current?.focus(), []);

  const at = (event: { clientX: number; clientY: number }) => {
    const box = sheet.current!.getBoundingClientRect();
    const x = (event.clientX - box.left - fitted.left) / (fitted.width * fitted.scale);
    const y = (event.clientY - box.top - fitted.top) / (fitted.height * fitted.scale);
    return x >= 0 && x < 1 && y >= 0 && y < 1 ? { x, y } : null;
  };

  const look = async (point: { x: number; y: number } | null) => {
    next.current = point;
    if (asking.current) return;
    asking.current = true;
    try {
      while (next.current) {
        const { x, y } = next.current;
        next.current = null;
        setUnder(await pageOf(ref).inspect(x, y));
      }
    } catch {
      setUnder(null);
    } finally {
      asking.current = false;
    }
  };

  const pick = async (event: PointerEvent) => {
    if (event.button !== 0 || picked) return;
    const point = at(event);
    if (!point) return;
    event.preventDefault();
    const page = pageOf(ref);
    try {
      const element = await page.inspect(point.x, point.y);
      if (!element) return;
      setPicked({
        element,
        source: page.source(point.x, point.y).then((named) => knownSource(thread, named)).catch(() => null),
        picture: takePicture(id, inView(element.box)).then(({ mime, data }) => ({ mime, data }), () => null),
      });
    } catch (error) {
      store().showError(`Cannot pick this element: ${String(error)}`);
    }
  };

  const add = async (text: string) => {
    if (!picked) return;
    const { element } = picked;
    const [source, picture] = await Promise.all([picked.source, picked.picture]);
    const { label, selector, text: said, field, width, height, styles } = element;
    addPageCard(
      thread,
      {
        kind: "element", tab, url, label, selector, text: said, width, height, styles,
        ...(field ? { field } : {}),
        ...(source ? { source } : {}),
        ...(picture ? { picture } : {}),
      },
      source ? `${label} · ${baseName(source)}` : label,
      text,
    );
    setPicked(null);
    setUnder(null);
    sheet.current?.focus();
  };

  const marked = picked?.element ?? under;
  const rect = marked && inRoom(marked.box, fitted);
  return (
    <div
      ref={sheet}
      tabIndex={-1}
      className="absolute inset-0 cursor-crosshair overflow-hidden outline-none"
      onPointerMove={(event) => !picked && void look(at(event))}
      onPointerLeave={() => {
        next.current = null;
        if (!picked) setUnder(null);
      }}
      onPointerDown={(event) => void pick(event)}
      onWheel={(event) => {
        const point = at(event);
        if (!point || picked) return;
        const again = () => void look(point);
        void pageOf(ref).scroll(point.x, point.y, event.deltaX / fitted.scale, event.deltaY / fitted.scale).then(again, () => {});
      }}
    >
      {marked && rect && <Mark label={marked.label} width={marked.width} height={marked.height} rect={rect} room={room} />}
      {picked && rect && (
        <NoteBox
          target={rect}
          room={room}
          add={(text) => void add(text)}
          cancel={() => {
            setPicked(null);
            sheet.current?.focus();
          }}
          stop={() => setTools(id, { picking: false })}
        />
      )}
    </div>
  );
}

const LABEL_HEIGHT = 20;

function Mark(props: { label: string; width: number; height: number; rect: Rect; room: Room }) {
  const { rect, room } = props;
  const above = rect.top >= LABEL_HEIGHT + 2;
  const rightward = rect.left < room.width / 2;
  return (
    <>
      <div
        className="pointer-events-none absolute rounded-sm border-2 border-primary bg-primary/20"
        style={{ left: rect.left - 1, top: rect.top - 1, width: rect.width + 2, height: rect.height + 2 }}
      />
      <div
        className="pointer-events-none absolute flex max-w-[calc(100%-8px)] gap-2 rounded-sm bg-primary px-1.5 font-mono text-meta leading-5 text-primary-foreground"
        style={{
          top: Math.min(Math.max(2, above ? rect.top - LABEL_HEIGHT - 3 : rect.top + 2), room.height - LABEL_HEIGHT - 2),
          ...(rightward ? { left: Math.max(4, rect.left - 1) } : { right: Math.max(4, room.width - rect.left - rect.width - 1) }),
        }}
      >
        <span className="truncate">{props.label}</span>
        <span className="flex-none">
          {props.width} × {props.height}
        </span>
      </div>
    </>
  );
}

const NOTE_WIDTH = 300;

function NoteBox(props: { target: Rect; room: Room; add: (text: string) => void; cancel: () => void; stop: () => void }) {
  const { target, room, add, cancel, stop } = props;
  const [text, setText] = useState("");
  const box = useRef<HTMLFormElement>(null);
  const width = Math.min(NOTE_WIDTH, room.width - 16);
  const [height, setHeight] = useState(110);
  useLayoutEffect(() => setHeight(box.current!.offsetHeight), [text, width]);
  const keys = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      stop();
    } else if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      add(text);
    }
  };
  return (
    <form
      ref={box}
      className="absolute flex cursor-auto flex-col gap-2 rounded-card border bg-popover p-2 text-popover-foreground shadow-lg"
      style={{ width, ...placeNote(target, { width, height }, room) }}
      onPointerDown={(event) => event.stopPropagation()}
      onPointerMove={(event) => event.stopPropagation()}
      onWheel={(event) => event.stopPropagation()}
      onKeyDown={keys}
      onSubmit={(event) => {
        event.preventDefault();
        add(text);
      }}
    >
      <Textarea
        autoFocus
        aria-label="Note on this element"
        placeholder="What about it?"
        className="max-h-32 min-h-11 resize-none"
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="flex items-center gap-1">
        <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">Esc to stop</span>
        <Button type="button" variant="ghost" size="sm" onClick={cancel}>
          Cancel
        </Button>
        <Button type="submit" size="sm">
          Add to message
        </Button>
      </div>
    </form>
  );
}
