// What is decided about a card of a review, by icons in its head, and the rest under "⋯".

import { EllipsisIcon, MessageSquareCheckIcon, MessageSquareOffIcon, MessageSquareTextIcon, Trash2Icon } from "lucide-react";

import type { Thread } from "../../api/protocol.gen";
import { COMMENT_KEY, SKIP_KEY } from "../../state/cardKeys";
import type { SkipMark } from "../../state/findingTalks";
import type { CommentMark } from "../../state/reviewComments";
import { store } from "../../state/store";
import { useReadOnly } from "./readOnly";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

const BUTTON =
  "touch-hit flex-none text-muted-foreground hover:text-foreground aria-disabled:cursor-default aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted-foreground";
const NAMED = "not-pointer-coarse:w-6 not-pointer-coarse:px-0";

/** Something to tell the author: the agent drafts it. Pressed again, the draft waits aside. */
export function CommentButton(props: {
  mark: CommentMark;
  press: () => void;
  /** The card around takes the key. */
  keyed?: boolean;
  /** There is room to name it where no pointer can hover over it. */
  named?: boolean;
}) {
  const { mark, press, keyed = false, named = false } = props;
  const { chosen, sent } = mark;
  const readOnly = useReadOnly();
  if (readOnly && !chosen) return null;
  const blocked = mark.blocked ?? (readOnly ? "Not sent to the author" : undefined);
  const Icon = sent ? MessageSquareCheckIcon : MessageSquareTextIcon;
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
            aria-label="Comment to the author"
            aria-pressed={chosen}
            aria-description={blocked}
            aria-keyshortcuts={keyed ? COMMENT_KEY : undefined}
            className={cn(
              BUTTON,
              sent
                ? "text-success hover:text-success aria-disabled:opacity-100 aria-disabled:hover:text-success"
                : "aria-pressed:bg-primary/15 aria-pressed:text-primary aria-pressed:hover:bg-primary/20 aria-pressed:hover:text-primary",
              !chosen && "aria-disabled:opacity-50",
              named ? NAMED : "w-6 px-0",
            )}
            onClick={press}
          />
        }
      >
        <Icon className="size-3.5" />
        {named && <span className="not-pointer-coarse:hidden">{sent ? "Sent" : "Comment"}</span>}
      </TooltipTrigger>
      <TooltipContent>
        {blocked ?? (chosen ? "Comment to the author, press to undo" : "Comment to the author")}
        {keyed && !blocked && <Kbd>{COMMENT_KEY}</Kbd>}
      </TooltipContent>
    </Tooltip>
  );
}

/** Nothing to tell the author here. One mark for a finding and for a question, pressed again to take it back. */
export function SkipButton(props: {
  mark: SkipMark;
  skip: (skipped: boolean) => void;
  /** The card around takes the key. */
  keyed?: boolean;
  /** There is room to name it where no pointer can hover over it. */
  named?: boolean;
}) {
  const { mark, skip, keyed = false, named = false } = props;
  const { skipped } = mark;
  const readOnly = useReadOnly();
  if (readOnly && !skipped) return null;
  const blocked = readOnly ? "Skipped" : mark.blocked;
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
            aria-label="Skip"
            aria-pressed={skipped}
            aria-description={blocked}
            aria-keyshortcuts={keyed ? SKIP_KEY : undefined}
            className={cn(
              BUTTON,
              "aria-pressed:bg-foreground/15 aria-pressed:text-foreground",
              !skipped && "aria-disabled:opacity-50",
              named ? NAMED : "w-6 px-0",
            )}
            onClick={() => skip(!skipped)}
          />
        }
      >
        <MessageSquareOffIcon className="size-3.5" />
        {named && <span className="not-pointer-coarse:hidden">{skipped ? "Skipped" : "Skip"}</span>}
      </TooltipTrigger>
      <TooltipContent>
        {blocked ?? (skipped ? "Skipped, press to undo" : "Skip")}
        {keyed && !blocked && <Kbd>{SKIP_KEY}</Kbd>}
      </TooltipContent>
    </Tooltip>
  );
}

/** Null when there is nothing else to do with the card. */
export function CardMenu({ questions, ofFinding = false, onDelete }: { questions: readonly Thread[]; ofFinding?: boolean; onDelete?: () => void }) {
  if (useReadOnly() || questions.length === 0) return null;
  const what = ofFinding || questions.length > 1 ? "Delete the conversation" : "Delete the question";
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" size="icon-xs" title="More" aria-label="More" className="flex-none text-muted-foreground hover:text-foreground" />}>
        <EllipsisIcon className="size-3.5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto min-w-48">
        <DropdownMenuItem
          variant="destructive"
          onClick={() => {
            onDelete?.();
            for (const { id } of questions) void store().deleteQuestion(id);
          }}
        >
          <Trash2Icon /> {what}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
