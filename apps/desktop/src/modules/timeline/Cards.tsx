import { ArrowUpDownIcon, ChevronDownIcon, GlobeIcon, GripVerticalIcon, TerminalIcon, XIcon } from "lucide-react";
import {
  type ClipboardEvent,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { dataUrl } from "../../state/attachments";
import { type CardOrder, type Note, dropIndex, excerpt, hasReplyOrder } from "../../state/notes";
import { showPicture } from "../../ui/kit";
import { underLiveText } from "../voice-input/SpokenText";
import { NumberBadge } from "./NumberBadge";
import { deleteNote, moveCard, orderOf, revealEntry, setCardOrder, takeFocus, useThreadNotes } from "../../state/threadNotes";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

const ORDERS: Record<CardOrder, string> = { reply: "As in the reply", added: "As added", custom: "Custom" };

/** What the composer does for the text field of a card, as for its own. */
export type CardField = {
  focus: (id: string, element: HTMLTextAreaElement) => void;
  change: (id: string, text: string) => void;
  select: () => void;
  blur: () => void;
  keyDown: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
  paste: (event: ClipboardEvent<HTMLTextAreaElement>) => void;
  /** Where the focus goes once a card is removed. */
  leave: () => void;
  /** The completion list open over the focused field. */
  completion: { field: string | null; listId: string; open: boolean };
  /** What is drawn over a field while something is dictated into it. */
  speech: (id: string, input: RefObject<HTMLTextAreaElement | null>, text: string, className: string) => ReactNode;
  /** The field whose own text `speech` draws as well. */
  speaksIn: string | null | undefined;
};

/** `middles` are those of the other cards, `edges` where the drop mark may be drawn. */
type Drag = {
  id: string;
  pointer: number;
  from: number;
  to: number;
  dy: number;
  /** How far the card may go up and down without leaving the list. */
  room: [number, number];
  middles: number[];
  edges: number[];
};

/** The cards of a thread's next message, inside the composer's frame. */
export function ComposerCards({ threadId, field }: { threadId: string; field: CardField }) {
  const state = useThreadNotes(threadId);
  const { cards, notes, manual, focus } = state;
  const order = orderOf(state);
  const list = useRef<HTMLOListElement>(null);
  const inputs = useRef(new Map<string, HTMLTextAreaElement>());
  const [drag, setDrag] = useState<Drag | null>(null);
  // Moving a card moves its nodes, which may take the focus away from them.
  const refocus = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    const element = focus === null ? undefined : inputs.current.get(focus);
    if (!element) return;
    takeFocus(threadId);
    element.focus({ preventScroll: true });
    element.scrollIntoView({ block: "nearest" });
  }, [threadId, focus, cards]);

  useLayoutEffect(() => {
    const element = refocus.current;
    refocus.current = null;
    if (!element) return;
    element.focus({ preventScroll: true });
    element.scrollIntoView({ block: "nearest" });
  }, [cards]);

  if (cards.length === 0) return null;

  const contentY = (clientY: number) => {
    const element = list.current!;
    return clientY - element.getBoundingClientRect().top + element.scrollTop;
  };

  const grab = (event: PointerEvent<HTMLElement>, id: string, from: number) => {
    if (event.button !== 0 || cards.length < 2) return;
    event.preventDefault();
    event.currentTarget.focus();
    event.currentTarget.setPointerCapture(event.pointerId);
    const items = [...list.current!.querySelectorAll<HTMLElement>(":scope > li")];
    const others = items.filter((_, index) => index !== from);
    const own = items[from]!;
    setDrag({
      id,
      pointer: contentY(event.clientY),
      from,
      to: from,
      dy: 0,
      room: [-own.offsetTop, list.current!.scrollHeight - own.offsetTop - own.offsetHeight],
      middles: others.map((item) => item.offsetTop + item.offsetHeight / 2),
      edges: [...others.map((item) => item.offsetTop), (others.at(-1)?.offsetTop ?? 0) + (others.at(-1)?.offsetHeight ?? 0)],
    });
  };

  const move = (event: PointerEvent<HTMLElement>) => {
    const element = list.current;
    if (!drag || !element) return;
    const box = element.getBoundingClientRect();
    if (event.clientY < box.top + 24) element.scrollTop -= 8;
    else if (event.clientY > box.bottom - 24) element.scrollTop += 8;
    const y = contentY(event.clientY);
    const dy = Math.max(drag.room[0], Math.min(y - drag.pointer, drag.room[1]));
    setDrag({ ...drag, dy, to: dropIndex(drag.middles, y) });
  };

  const drop = () => {
    if (!drag) return;
    moveCard(threadId, drag.id, drag.to);
    setDrag(null);
  };

  const keys = (event: KeyboardEvent, id: string, index: number) => {
    if (event.key === "Escape" && drag) {
      event.preventDefault();
      setDrag(null);
    }
    if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;
    event.preventDefault();
    event.stopPropagation();
    const to = index + (event.key === "ArrowUp" ? -1 : 1);
    if (to < 0 || to >= cards.length) return;
    refocus.current = event.target as HTMLElement;
    moveCard(threadId, id, to);
  };

  const options: CardOrder[] = [
    ...(hasReplyOrder(notes) ? (["reply"] as const) : []),
    "added",
    ...(manual.length > 0 ? (["custom"] as const) : []),
  ];
  return (
    <section aria-label="Notes" className="flex min-w-0 flex-col">
      <div className="flex min-h-10 items-center justify-between gap-2 border-b px-3.5 py-1.5 text-xs text-muted-foreground">
        <h3>{cards.length === 1 ? "1 note" : `${cards.length} notes`}</h3>
        {cards.length > 1 && options.length > 1 && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={<Button type="button" variant="outline" size="xs" aria-label={`Order: ${ORDERS[order]}`} />}
            >
              <ArrowUpDownIcon /> {ORDERS[order]} <ChevronDownIcon />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-52">
              <DropdownMenuRadioGroup value={order} onValueChange={(value: unknown) => setCardOrder(threadId, value as CardOrder)}>
                {options.map((option) => (
                  <DropdownMenuRadioItem key={option} value={option} closeOnClick>
                    {ORDERS[option]}
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
      <ol ref={list} className="relative flex max-h-[min(40vh,20rem)] flex-col overflow-x-hidden overflow-y-auto">
        {cards.map((card, index) => {
          const dragged = drag?.id === card.id;
          return (
            <li
              key={card.id}
              className={cn(
                "flex items-start gap-2 border-b px-3.5 py-2.5",
                dragged && "relative z-10 mr-1 ml-5 rotate-[-0.6deg] rounded-lg border border-primary bg-accent shadow-lg",
              )}
              style={dragged ? { translate: `0 ${drag.dy}px` } : undefined}
              onKeyDown={(event) => keys(event, card.id, index)}
            >
              <button
                type="button"
                data-slot="card-handle"
                className="touch-hit relative mt-0.5 flex-none cursor-grab touch-none rounded-sm text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring active:cursor-grabbing"
                aria-label={`Move note ${index + 1}: drag, or Alt+Up and Alt+Down`}
                title="Drag to reorder · Alt+↑/↓"
                onPointerDown={(event) => grab(event, card.id, index)}
                onPointerMove={move}
                onPointerUp={drop}
                onPointerCancel={() => setDrag(null)}
              >
                <GripVerticalIcon className="size-3.5" />
              </button>
              <NumberBadge number={index + 1} className="mt-0.5" />
              {card.page && <PagePicture card={card} />}
              <div className="min-w-0 flex-1">
                <CardQuote threadId={threadId} card={card} />
                <CardText card={card} inputs={inputs.current} field={field} />
              </div>
              <Button
                type="button"
                variant="ghost"
                size="icon-xs"
                className="flex-none text-muted-foreground"
                aria-label={`Remove note ${index + 1}`}
                title="Remove"
                onClick={() => {
                  deleteNote(threadId, card.id);
                  field.leave();
                }}
              >
                <XIcon />
              </Button>
            </li>
          );
        })}
        {drag && drag.to !== drag.from && (
          <li
            aria-hidden
            className="pointer-events-none absolute inset-x-2.5 z-20 h-0.5 bg-primary"
            style={{ top: Math.max(0, (drag.edges[drag.to] ?? 0) - 1) }}
          />
        )}
      </ol>
    </section>
  );
}

function PagePicture({ card }: { card: Note }) {
  const picture = card.page?.kind === "element" ? card.page.picture : undefined;
  if (!picture) {
    return (
      <span className="grid h-10 w-10 flex-none place-items-center rounded-control border bg-background text-muted-foreground">
        {card.page?.kind === "errors" ? <TerminalIcon className="size-4" /> : <GlobeIcon className="size-4" />}
      </span>
    );
  }
  const url = dataUrl(picture.mime, picture.data);
  return (
    <button
      type="button"
      data-slot="card-picture"
      className="h-10 w-[74px] flex-none overflow-hidden rounded-control border bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring"
      title="Show the picture"
      onClick={() => showPicture(card.quote, url)}
    >
      <img src={url} alt="" draggable={false} className="size-full object-contain" />
    </button>
  );
}

function CardQuote({ threadId, card }: { threadId: string; card: Note }) {
  if (card.page) {
    return (
      <p className="truncate font-mono text-xs text-muted-foreground" title={card.page.url}>
        {card.quote}
      </p>
    );
  }
  return (
    <button
      type="button"
      data-slot="card-quote"
      className="block w-full truncate text-left text-xs text-muted-foreground hover:text-foreground"
      title={card.fragment ? card.quote : "A note on the whole reply"}
      disabled={card.entryKey === ""}
      onClick={() =>
        revealEntry(threadId, card.entryKey, card.fragment ? { passage: { quote: card.quote, at: card.at } } : undefined)
      }
    >
      {excerpt(card.quote, 1, 160)}
    </button>
  );
}

function CardText(props: { card: Note; inputs: Map<string, HTMLTextAreaElement>; field: CardField }) {
  const { card, inputs, field } = props;
  const input = useRef<HTMLTextAreaElement>(null);
  const focused = field.completion.field === card.id && field.completion.open;

  // For browsers without `field-sizing`.
  useLayoutEffect(() => {
    const element = input.current;
    if (!element || CSS.supports("field-sizing", "content")) return;
    element.style.height = "auto";
    element.style.height = `${element.scrollHeight}px`;
  }, [card.text]);

  useLayoutEffect(() => {
    const element = input.current!;
    inputs.set(card.id, element);
    return () => void inputs.delete(card.id);
  }, [card.id, inputs]);

  return (
    <div className="grid min-w-0">
      <textarea
        ref={input}
        data-slot="input-group-control"
        rows={1}
        className={cn(
          "timeline-text-input block field-sizing-content max-h-40 w-full resize-none bg-transparent text-base text-foreground outline-none [grid-area:1/1] placeholder:text-muted-foreground md:text-sm",
          field.speaksIn === card.id && underLiveText,
        )}
        aria-label="Note text"
        placeholder={card.page ? "Write a note…" : "Write a reply…"}
        value={card.text}
        role="combobox"
        aria-autocomplete="list"
        aria-expanded={focused}
        aria-controls={focused ? field.completion.listId : undefined}
        onChange={(event) => field.change(card.id, event.target.value)}
        onFocus={(event) => field.focus(card.id, event.currentTarget)}
        onSelect={field.select}
        onBlur={field.blur}
        onKeyDown={field.keyDown}
        onPaste={field.paste}
      />
      {field.speech(card.id, input, card.text, "max-h-40")}
    </div>
  );
}
