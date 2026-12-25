import { MessageSquarePlusIcon, PencilIcon, StickyNoteIcon, Trash2Icon, XIcon } from "lucide-react";
import { type ReactNode, createContext, useContext, useEffect, useMemo, useRef, useState } from "react";

import { DRAFT_MARK, type Note, excerpt, notesOn } from "../../state/notes";
import {
  type NoteDraft,
  closeDraft,
  deleteNote,
  editSavedNote,
  revealEntry,
  saveDraftNote,
  startNote,
  useAnchored,
  useThreadNotes,
} from "./threadNotes";
import { useKeepInPlace } from "../../ui/kit/KeepInPlace";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

type NoteTarget = { threadId: string; entryKey: string };

const NoteTargetContext = createContext<NoteTarget | null>(null);

export function NoteTargetProvider(props: NoteTarget & { children: ReactNode }) {
  const { threadId, entryKey } = props;
  const target = useMemo(() => ({ threadId, entryKey }), [threadId, entryKey]);
  return <NoteTargetContext value={target}>{props.children}</NoteTargetContext>;
}

/** Null outside a timeline row. */
export function useNoteTarget(): NoteTarget | null {
  return useContext(NoteTargetContext);
}

/** Drawn only inside a timeline row; the note quotes the start of `text`. */
export function NoteButton(props: { text: string; className?: string }) {
  const target = useContext(NoteTargetContext);
  const keep = useKeepInPlace();
  const button = useRef<HTMLButtonElement>(null);
  if (!target) return null;
  return (
    <Tooltip>
      <TooltipTrigger
        delay={300}
        render={
          <Button
            ref={button}
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label="Leave a note on this reply"
            className={cn("text-muted-foreground hover:text-foreground", props.className)}
            onClick={() => {
              keep(button.current);
              startNote(target.threadId, { entryKey: target.entryKey, quote: props.text, fragment: false });
            }}
          />
        }
      >
        <MessageSquarePlusIcon />
      </TooltipTrigger>
      <TooltipContent>Note · sent with your next message</TooltipContent>
    </Tooltip>
  );
}

/**
 * Notes on one entry that its text does not show in place (`NotedText`): the entry has
 * no such text or the passage is not found in it.
 */
export function EntryNotes(props: { threadId: string; entryKey: string }) {
  const { threadId, entryKey } = props;
  const { notes, draft } = useThreadNotes(threadId);
  const inText = useAnchored(threadId, entryKey);
  const here = notesOn(notes, entryKey).filter((note) => !inText.includes(note.id));
  const onEntry = draft?.entryKey === entryKey ? draft : null;
  const editing =
    onEntry && !inText.includes(onEntry.noteId ?? DRAFT_MARK) ? onEntry : null;
  if (here.length === 0 && !editing) return null;
  return (
    <div className="mt-1 flex flex-col gap-1.5">
      {here.map((note) =>
        editing?.noteId === note.id ? (
          <NoteEditor key={note.id} threadId={threadId} draft={editing} initial={note.text} />
        ) : (
          <NoteCard key={note.id} threadId={threadId} note={note} />
        ),
      )}
      {editing && editing.noteId === null && <NoteEditor threadId={threadId} draft={editing} initial="" />}
    </div>
  );
}

function NoteCard({ threadId, note }: { threadId: string; note: Note }) {
  return (
    <div
      className="flex items-start gap-2 rounded-md border border-l-2 border-l-primary bg-card/60 px-2.5 py-1.5 text-sm"
      title="A note: it goes with your next message"
    >
      <StickyNoteIcon className="mt-0.5 size-3.5 shrink-0 text-primary" aria-hidden />
      <div className="min-w-0 flex-1">
        {note.fragment && (
          <div className="truncate text-xs text-muted-foreground italic" title={note.quote}>
            “{excerpt(note.quote, 1, 120)}”
          </div>
        )}
        <div className="whitespace-pre-wrap break-words">{note.text}</div>
      </div>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        aria-label="Edit the note"
        title="Edit the note"
        onClick={() => editSavedNote(threadId, note)}
      >
        <PencilIcon />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        aria-label="Delete the note"
        title="Delete the note"
        onClick={() => deleteNote(threadId, note.id)}
      >
        <XIcon />
      </Button>
    </div>
  );
}

/**
 * Under its entry it is a box of its own; in a popover over the passage (`popup`) the
 * popover is the box and the passage is in view already, so it is not quoted again.
 */
export function NoteEditor(props: {
  threadId: string;
  draft: NoteDraft;
  initial: string;
  popup?: boolean;
  /** So a popover knows whether closing it would lose something. */
  onTextChange?: (text: string) => void;
}) {
  const { threadId, draft, popup = false, onTextChange } = props;
  const [text, setText] = useState(props.initial);
  const input = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const element = input.current;
    if (!element) return;
    element.focus({ preventScroll: true });
    element.setSelectionRange(element.value.length, element.value.length);
  // A popover places itself; scrolling the timeline from it would pull the passage away.
    if (popup) return;
  // Waits a frame: the timeline makes room for it and its row is measured after this render.
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => element.closest("[data-note-editor]")?.scrollIntoView({ block: "nearest" }));
    });
    return () => cancelAnimationFrame(frame);
  }, [draft, popup]);

  const save = () => saveDraftNote(threadId, text);
  const noteId = draft.noteId;
  return (
    <div
      data-note-editor
      className={cn(
        "flex flex-col gap-1.5",
        !popup && "scroll-mb-8 rounded-md border border-l-2 border-l-primary bg-card px-2.5 py-2",
      )}
    >
      {draft.fragment && !popup && (
        <div className="line-clamp-2 text-xs text-muted-foreground italic" title={draft.quote}>
          “{excerpt(draft.quote, 2, 200)}”
        </div>
      )}
      <Textarea
        ref={input}
        rows={2}
        className="max-h-48 min-h-14"
        aria-label="Note"
        placeholder={draft.fragment ? "A note or a question on this passage…" : "A note or a question on this reply…"}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          onTextChange?.(event.target.value);
        }}
        // The timeline around takes Space and arrows for scrolling.
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Escape") {
            event.preventDefault();
            closeDraft(threadId);
            return;
          }
          if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
          event.preventDefault();
          save();
        }}
      />
      <div className="flex items-center gap-2">
        <span className="text-xs text-muted-foreground">
          {popup ? "Enter saves, Esc cancels" : "Sent with your next message · Enter saves, Esc cancels"}
        </span>
        <span className="ml-auto" />
        {noteId !== null && (
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label="Delete the note"
            title="Delete the note"
            onClick={() => deleteNote(threadId, noteId)}
          >
            <Trash2Icon />
          </Button>
        )}
        <Button type="button" variant="ghost" size="xs" onClick={() => closeDraft(threadId)}>
          Cancel
        </Button>
        <Button type="button" size="xs" onClick={save} disabled={text.trim() === "" && draft.noteId === null}>
          {draft.noteId === null ? "Add note" : text.trim() === "" ? "Delete note" : "Save"}
        </Button>
      </div>
    </div>
  );
}

export function ComposerNotes({ threadId }: { threadId: string }) {
  const { notes } = useThreadNotes(threadId);
  if (notes.length === 0) return null;
  return (
    <section aria-label="Notes" className="mb-2 rounded-lg border bg-card/60 px-3 py-2">
      <h3 className="mb-1 flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
        <StickyNoteIcon className="size-3.5" />
        {notes.length === 1 ? "A note" : `${notes.length} notes`} for your next message
      </h3>
      <ol className="flex max-h-40 flex-col gap-1 overflow-y-auto">
        {notes.map((note) => (
          <li key={note.id} className="flex items-center gap-1 text-sm">
            <Tooltip>
              <TooltipTrigger
                delay={400}
                render={
                  <Button
                    type="button"
                    variant="ghost"
                    size="xs"
                    className="h-auto min-w-0 flex-1 justify-start gap-2 px-1 py-0.5 text-left text-sm font-normal"
                    onClick={() => revealEntry(threadId, note.entryKey)}
                  />
                }
              >
                <span className="max-w-[45%] shrink-0 truncate text-xs text-muted-foreground italic">
                  “{excerpt(note.quote, 1, 80)}”
                </span>
                <span className="min-w-0 flex-1 truncate">{note.text}</span>
              </TooltipTrigger>
              <TooltipContent className="max-w-96 whitespace-pre-wrap">Show where it is left · {note.text}</TooltipContent>
            </Tooltip>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label="Edit the note"
              title="Edit it where it is left"
              onClick={() => {
                editSavedNote(threadId, note);
                revealEntry(threadId, note.entryKey);
              }}
            >
              <PencilIcon />
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label="Remove the note"
              title="Remove the note"
              onClick={() => deleteNote(threadId, note.id)}
            >
              <XIcon />
            </Button>
          </li>
        ))}
      </ol>
    </section>
  );
}
