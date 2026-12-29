// The user's approval of the change, in the head of its review. Giving it is confirmed, taking it
// back is not.

import { CheckIcon, LoaderCircleIcon, TriangleAlertIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { ApprovalOutcome, Thread, ThreadReview } from "../../api/protocol.gen";
import { talksOf } from "../../state/findingTalks";
import { questionsOf } from "../../state/reviewQuestions";
import { unseenFindings, unseenWords } from "../../state/reviewSending";
import { store, useApp } from "../../state/store";
import { sentence } from "../../util/format";
import { UpdateButton, shortCommit } from "./parts";
import type { Approval } from "./useApproval";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@/components/ui/popover";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

export const AUTO_MERGE = "Auto-merge is on: this may merge it";

export function Warning({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 text-warning">
      <TriangleAlertIcon aria-hidden className="mt-0.5 size-4 flex-none" />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </p>
  );
}

export function ApproveButton({ thread, review, approval, service }: { thread: Thread; review: ThreadReview; approval: Approval; service: string }) {
  const { offered, now, error, deciding, decide } = approval;
  const [asking, setAsking] = useState(false);
  if (!offered) return null;
  const mine = now?.by_me === true;
  // There is nothing left to approve.
  if (now && now.state !== "open" && !mine) return null;
  const blocked = now ? now.blocked : (error ?? `Asking ${service} whether you approve of it…`);
  if (mine || blocked) {
    const takeBack = async () => {
      const outcome = await decide(null);
      if (outcome.kind === "refused" || outcome.kind === "unsure") store().showError(`The approval was not taken back: ${outcome.message}`);
    };
    return (
      <Tooltip>
        <TooltipTrigger
          delay={300}
          render={
            <Button
              variant="outline"
              size="sm"
              // One that is only disabled would not say why.
              disabled={Boolean(blocked) || deciding}
              focusableWhenDisabled
              aria-pressed={mine}
              aria-description={blocked ? sentence(blocked) : undefined}
              className={cn("aria-disabled:cursor-default", mine ? "text-success hover:text-success" : "aria-disabled:opacity-50")}
              onClick={() => void takeBack()}
            />
          }
        >
          {deciding ? <LoaderCircleIcon className="animate-spin" /> : <CheckIcon />}
          {mine ? "Approved" : "Approve"}
        </TooltipTrigger>
        <TooltipContent side="bottom">{blocked ? sentence(blocked) : "Approved by you, press to take it back"}</TooltipContent>
      </Tooltip>
    );
  }
  return (
    <Popover
      open={asking}
      onOpenChange={(open) => {
        setAsking(open);
        if (open) void approval.read();
      }}
    >
      <PopoverTrigger render={<Button variant="outline" size="sm" />}>
        <CheckIcon /> Approve
      </PopoverTrigger>
      <PopoverContent align="end" className="w-80 max-w-[calc(100vw-2rem)] p-3">
        <Confirmation thread={thread} review={review} approval={approval} close={() => setAsking(false)} />
      </PopoverContent>
    </Popover>
  );
}

function Confirmation({ thread, review, approval, close }: { thread: Thread; review: ThreadReview; approval: Approval; close: () => void }) {
  const { now, deciding, decide } = approval;
  const threads = useApp((state) => state.threads);
  const unseen = unseenFindings(thread, talksOf(questionsOf(threads, thread.id))).length;
  const [came, setCame] = useState<ApprovalOutcome | null>(null);
  const approve = async () => {
    const outcome = await decide(review.head);
    if (outcome.kind === "done") close();
    else setCame(outcome);
  };
  const moved = came?.kind === "behind" || (now !== null && now.head !== review.head);
  return (
    <>
      <PopoverTitle className="font-semibold">
        Approve {review.label} at {shortCommit(review.head)}?
      </PopoverTitle>
      {moved ? (
        <Warning>
          {review.label} has newer commits than the one you looked at{came && ", so it was not approved"}.
        </Warning>
      ) : (
        <>
          {unseen > 0 && <Warning>{unseenWords(unseen)}</Warning>}
          {now?.auto_merge && <Warning>{AUTO_MERGE}</Warning>}
          {now?.required != null && <p className="text-muted-foreground">{`${now.given} of ${now.required} approvals so far`}</p>}
        </>
      )}
      {(came?.kind === "refused" || came?.kind === "unsure") && (
        <p className="text-destructive wrap-anywhere" role="alert">
          {came.kind === "refused" ? "Not approved" : "It is not known whether it is approved"}: {came.message}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="outline" size="sm" onClick={close}>
          Cancel
        </Button>
        {moved ? (
          <UpdateButton threadId={thread.id} size="sm" done={close} />
        ) : (
          <Button size="sm" disabled={deciding} onClick={() => void approve()}>
            {deciding && <LoaderCircleIcon className="animate-spin" />}
            {deciding ? "Approving…" : "Approve"}
          </Button>
        )}
      </div>
    </>
  );
}
