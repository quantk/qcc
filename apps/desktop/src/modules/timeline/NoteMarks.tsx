import { MessageSquareTextIcon, StickyNoteIcon } from "lucide-react";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { findQuote } from "../../state/noteAnchor";
import { DRAFT_MARK, type NoteMark } from "../../state/notes";
import { type NoteDraft, closeDraft, editSavedNote, setAnchored, useEntryMarks, useNoteDraft } from "../../state/threadNotes";
import { NumberBadge } from "./NumberBadge";
import { NoteEditor, useNoteTarget } from "./Notes";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/**
 * Note passages are painted with the CSS Custom Highlight API, which marks ranges without
 * touching the nodes (they are React's and react-markdown's). One highlight per mark kind,
 * styled in `styles.css` (`::highlight(qcc-note)`, …). Without the API only the margin
 * markers show.
 */
const HIGHLIGHTS: Record<NoteMark["state"], string> = {
  pending: "qcc-note",
  draft: "qcc-note-draft",
  sent: "qcc-note-sent",
};

function highlight(state: NoteMark["state"]): Highlight | null {
  if (typeof CSS === "undefined" || !("highlights" in CSS) || typeof Highlight === "undefined") return null;
  const name = HIGHLIGHTS[state];
  let found = CSS.highlights.get(name);
  if (!found) {
    found = new Highlight();
    CSS.highlights.set(name, found);
  }
  return found;
}

/** `range` is null for a note on the whole reply; `end` is the right edge of a passage's last line. */
type Placed = { mark: NoteMark; range: Range | null; top: number; end: number | null };

function textNodes(root: Node): Text[] {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node as Text);
  return nodes;
}

function caretAt(x: number, y: number): { node: Node; offset: number } | null {
  if ("caretPositionFromPoint" in document && typeof document.caretPositionFromPoint === "function") {
    const position = document.caretPositionFromPoint(x, y);
    return position ? { node: position.offsetNode, offset: position.offset } : null;
  }
  const range = document.caretRangeFromPoint?.(x, y);
  return range ? { node: range.startContainer, offset: range.startOffset } : null;
}

/**
 * A reply's text with its notes shown in place: each noted passage highlighted with a
 * marker in the margin (a note on the whole reply marks its first line). A note whose
 * passage is not found here stays a card under the entry (`EntryNotes`). Outside a
 * timeline row it is just the text.
 */
export function NotedText({ text, children }: { text: string; children: ReactNode }) {
  const target = useNoteTarget();
  if (!target) return children;
  return (
    <Noted threadId={target.threadId} entryKey={target.entryKey} text={text}>
      {children}
    </Noted>
  );
}

function Noted(props: { threadId: string; entryKey: string; text: string; children: ReactNode }) {
  const { threadId, entryKey, text } = props;
  const marks = useEntryMarks(threadId, entryKey);
  const draft = useNoteDraft(threadId);
  const frame = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const found = useRef<{ mark: NoteMark; range: Range | null }[]>([]);
  const [placed, setPlaced] = useState<Placed[]>([]);
  const [shown, setShown] = useState<string | null>(null);
  const [redrawn, setRedrawn] = useState(0);

  // Measured again whenever the text moves under the marks.
  const measure = useCallback(() => {
    const box = frame.current?.getBoundingClientRect();
    if (!box) return;
    if (found.current.length === 0) return setPlaced((current) => (current.length === 0 ? current : []));
    setPlaced(
      found.current.map(({ mark, range }) => {
        const lines = range ? [...range.getClientRects()].filter((rect) => rect.width > 0 && rect.height > 0) : [];
        // A number sits at the end of its passage, the other marks in the margin by its start.
        const last = mark.number === null ? undefined : lines.at(-1);
        const line = last ?? lines[0];
        return { mark, range, top: line ? line.top - box.top : 0, end: last ? last.right - box.left : null };
      }),
    );
  }, []);

  // In a layout effect, so a note does not flash as a card under the entry before it is placed.
  useLayoutEffect(() => {
    const root = body.current;
    if (!root || marks.length === 0) {
      found.current = [];
      setPlaced((current) => (current.length === 0 ? current : []));
      setAnchored(threadId, entryKey, []);
      return;
    }
    const nodes = textNodes(root);
    const pieces = nodes.map((node) => node.data);
    const here: { mark: NoteMark; range: Range | null }[] = [];
    for (const mark of marks) {
      if (!mark.fragment) {
        here.push({ mark, range: null });
        continue;
      }
      const anchor = findQuote(pieces, mark.quote, mark.at);
      if (!anchor) continue;
      const range = document.createRange();
      range.setStart(nodes[anchor.start.piece]!, anchor.start.offset);
      range.setEnd(nodes[anchor.end.piece]!, anchor.end.offset);
      here.push({ mark, range });
    }
    found.current = here;
    for (const { mark, range } of here) if (range) highlight(mark.state)?.add(range);
    setAnchored(
      threadId,
      entryKey,
      here.filter(({ mark }) => mark.state !== "sent").map(({ mark }) => mark.id),
    );
    measure();
    return () => {
      for (const { mark, range } of here) if (range) highlight(mark.state)?.delete(range);
    };
  }, [marks, text, redrawn, threadId, entryKey, measure]);

  // Parts of a reply are drawn after it, as highlighted code is once the highlighter has
  // loaded: the new nodes take the ranges on the old ones with them.
  const marked = marks.length > 0;
  useEffect(() => {
    const root = body.current;
    if (!root || !marked) return;
    const redraw = () => setRedrawn((count) => count + 1);
    const observer = new MutationObserver(redraw);
    observer.observe(root, { childList: true, subtree: true });
    // What changed between the layout effect and here went unseen.
    redraw();
    return () => observer.disconnect();
  }, [marked]);

  // Gone from the timeline (scrolled out, another thread): the cards are not its to hide.
  useEffect(() => () => setAnchored(threadId, entryKey, []), [threadId, entryKey]);

  useEffect(() => {
    const element = frame.current;
    if (!element) return;
    const observer = new ResizeObserver(() => measure());
    observer.observe(element);
    return () => observer.disconnect();
  }, [measure]);

  // Not when the click ends a selection or lands on a link or button inside the text.
  const pick = (event: MouseEvent) => {
    if (found.current.length === 0) return;
    if (!window.getSelection()?.isCollapsed) return;
    if ((event.target as Element).closest("a, button")) return;
    const at = caretAt(event.clientX, event.clientY);
    if (!at) return;
    const hit = found.current.find(({ range }) => range?.isPointInRange(at.node, at.offset));
    if (!hit) return;
    if (hit.mark.state === "pending" && hit.mark.note) editSavedNote(threadId, hit.mark.note);
    else if (hit.mark.state === "sent") setShown(hit.mark.id);
  };

  return (
    <div ref={frame} className="relative">
      <div ref={body} data-note-text onClick={pick}>
        {props.children}
      </div>
      {placed.map((place, index) => {
        const before = placed
          .slice(0, index)
          .filter((other) => Math.abs(other.top - place.top) < 8 && Math.abs((other.end ?? -99) - (place.end ?? -99)) < 8).length;
        return (
          <Marker
            key={place.mark.id}
            threadId={threadId}
            place={place}
            draft={draft}
            shown={shown === place.mark.id}
            show={(open) => setShown(open ? place.mark.id : null)}
            style={
              place.end === null
                ? { top: place.top, left: -22 - before * 16 }
                : { top: place.top - 8, left: place.end - 5 + before * 13 }
            }
          />
        );
      })}
    </div>
  );
}

function Marker(props: {
  threadId: string;
  place: Placed;
  draft: NoteDraft | null;
  shown: boolean;
  show: (open: boolean) => void;
  style: CSSProperties;
}) {
  const { threadId, place, draft, shown, show } = props;
  const { mark, range } = place;
  const trigger = useRef<HTMLButtonElement>(null);
  const dirty = useRef(false);
  const editing = mark.state === "draft" || (mark.state === "pending" && draft?.noteId === mark.id);
  const open = mark.state === "sent" ? shown : editing;

  // The editor's popover needs its passage in view.
  useEffect(() => {
    if (!editing) return;
    dirty.current = false;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => trigger.current?.scrollIntoView({ block: "nearest" }));
    });
    return () => cancelAnimationFrame(frame);
  }, [editing]);

  const change = (next: boolean, details: { reason: string }) => {
    if (mark.state === "sent") return show(next);
    if (next) {
      if (mark.note) editSavedNote(threadId, mark.note);
      return;
    }
    // A press elsewhere does not throw away what was typed; Escape and Cancel do.
    if (details.reason === "outside-press" && dirty.current) return;
    if (editing) closeDraft(threadId);
  };

  // Anchored to the passage, not the marker, so it does not cover the passage.
  const anchor = range ? { getBoundingClientRect: () => range.getBoundingClientRect() } : trigger;
  const sent = mark.state === "sent";
  const label = sent
    ? "A note sent with a message"
    : mark.state === "draft"
      ? "A new note"
      : "A note: it goes with your next message";
  const Icon = sent ? MessageSquareTextIcon : StickyNoteIcon;

  const button = (
    <PopoverTrigger
      openOnHover={sent}
      delay={300}
      render={
        <Button
          ref={trigger}
          type="button"
          variant="ghost"
          size="icon-xs"
          data-note-margin={place.end === null ? "" : undefined}
          aria-label={sent ? "Show the sent note" : mark.number === null ? "Edit the note" : `Edit note ${mark.number}`}
          className={cn(
            "absolute size-5",
            // A number rides above the end of its passage, clear of the words that follow.
            mark.number !== null && "size-3.5 rounded-full p-0",
            sent ? "text-faint hover:text-muted-foreground" : "text-primary hover:text-primary",
          )}
          style={props.style}
        />
      }
    >
      {mark.number === null ? <Icon className="size-3.5" /> : <NumberBadge number={mark.number} className="h-3.5 min-w-3.5 text-[10px]" />}
    </PopoverTrigger>
  );

  return (
    <Popover open={open} onOpenChange={change}>
      {mark.state === "pending" && mark.note ? (
        <Tooltip disabled={editing || mark.note.text === ""}>
          <TooltipTrigger delay={300} render={button} />
          <TooltipContent className="max-w-80 whitespace-pre-wrap">{mark.note.text}</TooltipContent>
        </Tooltip>
      ) : (
        button
      )}
      <PopoverContent
        anchor={anchor}
        side="bottom"
        align="start"
        className={cn(sent ? "w-80" : "w-96")}
        aria-label={label}
        initialFocus={!sent}
      >
        {sent ? (
          <div className="flex flex-col gap-1">
            <div className="text-xs text-muted-foreground">Sent with a message</div>
            <div className="whitespace-pre-wrap break-words">{mark.note?.text}</div>
          </div>
        ) : (
          draft &&
          editing && (
            <NoteEditor
              key={draft.noteId ?? DRAFT_MARK}
              threadId={threadId}
              draft={draft}
              initial={mark.note?.text ?? ""}
              popup
              onTextChange={(text) => {
                dirty.current = text !== (mark.note?.text ?? "");
              }}
            />
          )
        )}
      </PopoverContent>
    </Popover>
  );
}
