import { MessageSquarePlusIcon, Trash2Icon } from "lucide-react";
import { type ReactNode, createContext, useContext, useEffect, useMemo, useRef, useState } from "react";

import { DRAFT_MARK, excerpt } from "../../state/notes";
import {
  type NoteDraft,
  closeDraft,
  deleteNote,
  saveDraftNote,
  startNote,
  useAnchored,
  useNoteDraft,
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

/** A new note on what the entry's text cannot show in place is written under the entry. */
export function EntryNotes(props: { threadId: string; entryKey: string }) {
  const { threadId, entryKey } = props;
  const draft = useNoteDraft(threadId);
  const inText = useAnchored(threadId, entryKey);
  if (draft?.entryKey !== entryKey || draft.noteId !== null || inText.includes(DRAFT_MARK)) return null;
  return (
    <div className="mt-1">
      <NoteEditor threadId={threadId} draft={draft} initial="" />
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
          {draft.noteId === null ? "Add note" : text.trim() === "" && props.initial !== "" ? "Delete note" : "Save"}
        </Button>
      </div>
    </div>
  );
}
