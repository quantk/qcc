import { ArrowRightIcon, CircleCheckIcon, CircleDashedIcon, CircleSlashIcon, CircleXIcon, ExternalLinkIcon, LoaderCircleIcon, RefreshCwIcon, ThumbsUpIcon } from "lucide-react";
import { useState } from "react";

import type { ReviewApprovals, ReviewChecks, ReviewSourceInfo, ThreadId } from "../../api/protocol.gen";
import { approvalsLine } from "../../state/reviews";
import { store } from "../../state/store";
import { openExternal } from "../../ui/kit/openExternal";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export function SourceMark({ source }: { source: ReviewSourceInfo }) {
  return (
    <Badge variant="outline" className="flex-none px-1.5 text-count text-muted-foreground" title={source.name}>
      {source.mark}
    </Badge>
  );
}

const CHECKS = {
  running: { icon: CircleDashedIcon, word: "running", tone: "text-info" },
  passed: { icon: CircleCheckIcon, word: "passed", tone: "text-success" },
  failed: { icon: CircleXIcon, word: "failed", tone: "text-destructive" },
  stopped: { icon: CircleSlashIcon, word: "stopped", tone: "text-muted-foreground" },
} as const;

export function ChecksMark({ checks, full = false }: { checks: ReviewChecks; full?: boolean }) {
  const { icon: Icon, word, tone } = CHECKS[checks];
  return (
    <span className={cn("inline-flex items-center whitespace-nowrap", full ? "gap-2" : "gap-1", tone)} title={`Checks ${word}`}>
      <Icon aria-hidden className="size-3.5" />
      {full ? `Checks ${word}` : word}
    </span>
  );
}

export function ApprovalsMark({ approvals, full = false }: { approvals: ReviewApprovals; full?: boolean }) {
  const { given, required, enough, by_me: mine } = approvals;
  const line = approvalsLine(approvals);
  return (
    <span
      className={cn("inline-flex items-center whitespace-nowrap", full ? "gap-2" : "gap-1", enough ? "text-success" : "text-muted-foreground")}
      title={line}
    >
      <ThumbsUpIcon aria-hidden className="size-3.5" />
      {full ? line : `${given}${required != null ? `/${required}` : ""}${mine ? " · you" : ""}`}
    </span>
  );
}

export function Branches({ source, target }: { source: string; target: string }) {
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-meta text-muted-foreground">
      <code className="min-w-0 truncate rounded-sm bg-muted px-1.5 py-0.5" title={source}>
        {source}
      </code>
      <ArrowRightIcon aria-label="into" className="size-3.5 flex-none" />
      <code className="max-w-1/2 min-w-0 flex-none truncate rounded-sm bg-muted px-1.5 py-0.5" title={target}>
        {target}
      </code>
    </span>
  );
}

export function OpenOutside({ url, name }: { url: string; name?: string }) {
  const label = name ? `Open in ${name}` : "Open in the browser";
  return (
    <Button variant="ghost" size="icon-sm" className="flex-none text-muted-foreground" title={label} aria-label={label} onClick={() => openExternal(url)}>
      <ExternalLinkIcon />
    </Button>
  );
}

/** As the user knows a commit. */
export const shortCommit = (commit: string): string => commit.slice(0, 7);

/** Brings the review to the latest commit of its change, or says next to it why not. */
export function UpdateButton({ threadId, size = "xs", done }: { threadId: ThreadId; size?: "xs" | "sm"; done?: () => void }) {
  const [updating, setUpdating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const update = async () => {
    setUpdating(true);
    setError(null);
    const refused = await store().updateReview(threadId);
    setError(refused);
    setUpdating(false);
    if (refused === null) done?.();
  };
  return (
    <>
      <Button
        variant="outline"
        size={size}
        className="text-foreground"
        title="Fetch the new commits and show the change as it is now. Files that did not change stay viewed"
        disabled={updating}
        onClick={() => void update()}
      >
        {updating ? <LoaderCircleIcon className="animate-spin" /> : <RefreshCwIcon />}
        {updating ? "Updating…" : "Update"}
      </Button>
      {error && (
        <p className="basis-full whitespace-pre-line text-destructive wrap-anywhere" role="alert">
          Not updated: {error}
        </p>
      )}
    </>
  );
}
