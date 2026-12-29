import { ArrowRightIcon, CircleCheckIcon, CircleDashedIcon, CircleSlashIcon, CircleXIcon, ExternalLinkIcon, LoaderCircleIcon, type LucideIcon, RefreshCwIcon, ThumbsUpIcon } from "lucide-react";
import { useState } from "react";

import type { ReviewApprovals, ReviewChecks, ReviewSourceInfo, ThreadId } from "../../api/protocol.gen";
import { approvalsLine } from "../../state/reviews";
import { store } from "../../state/store";
import { StatusDot } from "../../ui/kit";
import { openExternal } from "../../ui/kit/openExternal";
import { relativeTime } from "../../util/format";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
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

export function ago(at: number, now: number): string {
  const time = relativeTime(at, now);
  return time === "now" ? "just now" : /^\d+[mhd]$/.test(time) ? `${time} ago` : time;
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

type Choice<T extends string> = {
  value: T;
  label: string;
  icon?: LucideIcon;
  count?: number;
  /** What the dot beside it says. */
  news?: string;
  tip?: string;
  keys?: string;
  /** Why it cannot be picked. */
  blocked?: string;
};

/** One of a few, side by side. `onCard`: over the colour of a card, which the usual mark is lost on. */
export function Choices<T extends string>(props: {
  label: string;
  value: T;
  choices: readonly Choice<T>[];
  pick: (value: T) => void;
  onCard?: boolean;
}) {
  const { label, value, choices, pick, onCard = false } = props;
  const change = (next: string | undefined) => {
    const choice = choices.find((one) => one.value === next);
    if (choice && !choice.blocked) pick(choice.value);
  };
  return (
    <ToggleGroup variant="outline" size="sm" spacing={0} aria-label={label} value={[value]} onValueChange={([next]) => change(next)}>
      {choices.map(({ value, label, icon: Icon, count, news, tip, keys, blocked }) => {
        const item = (
          <ToggleGroupItem
            key={value}
            value={value}
            // One that is only disabled would not say why.
            aria-disabled={blocked !== undefined}
            aria-description={blocked}
            aria-keyshortcuts={keys}
            className={cn(
              "gap-1.5 text-muted-foreground tabular-nums aria-disabled:opacity-50 aria-disabled:hover:bg-transparent aria-disabled:hover:text-muted-foreground aria-pressed:text-foreground",
              onCard ? "aria-pressed:bg-input" : "aria-pressed:bg-accent",
            )}
          >
            {Icon && <Icon aria-hidden />}
            {label}
            {count !== undefined && ` ${count}`}
            {news && <StatusDot tone="waiting" title={news} />}
          </ToggleGroupItem>
        );
        if (!tip && !blocked) return item;
        return (
          <Tooltip key={value}>
            <TooltipTrigger delay={300} render={item} />
            <TooltipContent>
              {blocked ?? tip}
              {!blocked && keys && <Kbd>{keys}</Kbd>}
            </TooltipContent>
          </Tooltip>
        );
      })}
    </ToggleGroup>
  );
}
