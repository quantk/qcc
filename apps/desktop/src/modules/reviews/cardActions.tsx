// What is decided about a card of a review, by icons in its head, and the rest under "⋯".

import { CheckCheckIcon, EllipsisIcon, MessageSquareOffIcon, MessageSquareTextIcon, SparklesIcon, Trash2Icon, Undo2Icon } from "lucide-react";
import type { ReactNode } from "react";

import type { ReviewComment, Thread, ThreadId } from "../../api/protocol.gen";
import { COMMENT_KEY, RESOLVE_KEY, SKIP_KEY } from "../../state/cardKeys";
import { type CommentMark, writingState } from "../../state/reviewComments";
import type { Closing } from "../../state/reviewThreads";
import { store, useApp } from "../../state/store";
import { useReadOnly } from "./readOnly";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

/** Begins a draft for the code host. Pressed again, the draft waits aside. */
export function CommentButton({ mark, press, named = false }: { mark: CommentMark; press: () => void; named?: boolean }) {
  const { label, chosen } = mark;
  if (useReadOnly()) return null;
  return (
    <IconAction label={label} keys={COMMENT_KEY} blocked={mark.blocked} pressed={chosen} tip={chosen ? `${label}, press to undo` : label} name={named ? "Comment" : undefined} press={press}>
      <MessageSquareTextIcon className="size-3.5" />
    </IconAction>
  );
}

/** Closes a thread for the user alone, or for everybody, or opens it again. */
export function CloseButton(props: { closing: Closing | null; close: (closed: boolean) => void; service: string; named?: boolean }) {
  const { closing, close, service, named = false } = props;
  if (useReadOnly() || !closing) return null;
  const { how, closed, blocked } = closing;
  const everybody = how === "resolve";
  const name = closed ? "Reopen" : everybody ? "Resolve" : "Skip";
  const label = closed ? "Open it again" : everybody ? "Resolve it" : "Skip";
  const tip = everybody ? `${label} in ${service}, for everybody` : label;
  const Icon = closed ? Undo2Icon : everybody ? CheckCheckIcon : MessageSquareOffIcon;
  return (
    <IconAction label={tip} keys={everybody ? RESOLVE_KEY : SKIP_KEY} blocked={blocked} tip={tip} name={named ? name : undefined} press={() => close(!closed)}>
      <Icon className="size-3.5" />
    </IconAction>
  );
}

export function IconAction(props: {
  label: string;
  keys: string;
  blocked?: string;
  pressed?: boolean;
  tip: string;
  /** Said under the icon where no pointer can hover over it. */
  name?: string;
  press: () => void;
  children: ReactNode;
}) {
  const { label, keys, blocked, pressed, tip, name, press, children } = props;
  return (
    <Tooltip>
      <TooltipTrigger
        delay={300}
        render={
          <Button
            variant="ghost"
            size="xs"
            // One that is only disabled would not say why.
            disabled={blocked !== undefined}
            focusableWhenDisabled
            aria-label={label}
            aria-pressed={pressed}
            aria-description={blocked}
            aria-keyshortcuts={keys}
            className="touch-hit relative w-6 flex-none overflow-visible px-0 text-muted-foreground hover:text-foreground aria-disabled:cursor-default aria-disabled:opacity-50 aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted-foreground aria-pressed:bg-primary/15 aria-pressed:text-primary aria-pressed:hover:bg-primary/20 aria-pressed:hover:text-primary"
            onClick={press}
          />
        }
      >
        {children}
        {name && <span className="absolute top-5 left-1/2 -translate-x-1/2 text-count/4 font-normal whitespace-nowrap not-pointer-coarse:hidden">{name}</span>}
      </TooltipTrigger>
      <TooltipContent>
        {blocked ?? tip}
        {!blocked && <Kbd>{keys}</Kbd>}
      </TooltipContent>
    </Tooltip>
  );
}

/** What else can be done with a comment the user wrote. */
export function DraftMenu({ review, comment }: { review: ThreadId; comment: ReviewComment }) {
  const writing = useApp((state) => writingState(comment, comment.writer ? state.threads[comment.writer] : undefined));
  if (useReadOnly() || comment.state.kind !== "draft") return null;
  const write = async () => {
    const refused = await store().rewriteComment(review, comment.id);
    if (refused) store().showError(refused);
  };
  return (
    <More>
      {comment.text && !comment.writer && writing === null && (
        <DropdownMenuItem onClick={() => void write()}>
          <SparklesIcon /> Let the agent write it out
        </DropdownMenuItem>
      )}
      <DropdownMenuItem variant="destructive" onClick={() => void store().putCommentAside(review, comment.id)}>
        <Trash2Icon /> Discard the draft
      </DropdownMenuItem>
    </More>
  );
}

function More({ children }: { children: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" size="icon-xs" title="More" aria-label="More" className="touch-hit flex-none text-muted-foreground hover:text-foreground" />}>
        <EllipsisIcon className="size-3.5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto min-w-48">
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Null when there is nothing else to do with the conversation. */
export function TalkMenu({ questions }: { questions: readonly Thread[] }) {
  if (useReadOnly() || questions.length === 0) return null;
  return (
    <More>
      <DropdownMenuItem
        variant="destructive"
        onClick={() => {
          for (const { id } of questions) void store().deleteQuestion(id);
        }}
      >
        <Trash2Icon /> Delete the conversation
      </DropdownMenuItem>
    </More>
  );
}
