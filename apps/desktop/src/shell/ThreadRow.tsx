import { ChevronRightIcon, GitForkIcon, PinIcon } from "lucide-react";
import type { PointerEvent, ReactElement } from "react";

import type { Thread } from "../api/protocol.gen";
import {
  agentMark,
  attentionLabel,
  rowStatus,
  threadTitle,
  type AgentMark as Mark,
  type RowStatus,
  type TreeRow,
} from "../state/selectors";
import { hasNews, reviewLine, rowTone } from "../state/startedReviews";
import { attentionTone } from "../state/status";
import { store, useApp } from "../state/store";
import { type GroupPlace, showsProjectLabel } from "../state/threadList";
import { ThreadBadges } from "../ui/badges";
import { AgentMarkView, RepoChip, ThreadMenu } from "../ui/kit";
import { StatusDot } from "../ui/kit/StatusMark";
import { plural, relativeTime } from "../util/format";
import type { DragState } from "./useThreadDrag";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

const MAX_INDENT = 4;
/** Where a root's chevron column starts. */
const PAD = 8;
const CHEVRON_ICON = 14;
/** The room a parent's chevron takes left of its dot. */
const CHEVRON = CHEVRON_ICON + 4;
const DOT = 8;
/**
 * Every root keeps a chevron column, empty without children, so a parent's dot lines up with
 * its childless siblings' and the chevron alone does not read as nesting.
 */
const ROOT_DOT = PAD + CHEVRON;
/**
 * How far a child's dot stands right of its parent's: past the parent's dot and the start of its title,
 * with room left of the dot for the child's own chevron when it has children.
 */
const INDENT = 24;

function dotX(depth: number) {
  return ROOT_DOT + depth * INDENT;
}

export function ThreadRow({
  row,
  place,
  groupKey,
  pinned,
  now,
  drag,
  branch = false,
  onPointerDown,
  wasDragged,
}: {
  row: TreeRow;
  /** Null outside a group (search results): the row then always names its project. */
  place: GroupPlace | null;
  groupKey: string | null;
  pinned: boolean;
  now: number;
  drag: DragState | null;
  /** Set apart from the row above: a family starts or has just ended. */
  branch?: boolean;
  onPointerDown?: (event: PointerEvent) => void;
  wasDragged: () => boolean;
}) {
  const { thread, depth, children } = row;
  const seen = useApp((state) => state.seen);
  const selected = useApp((state) => state.selected) === thread.id;
  const plugins = useApp((state) => state.allPlugins);
  const threads = useApp((state) => state.threads);
  const size = useApp((state) => state.reviewSizes[thread.id]);
  const kept = useApp((state) => state.discussions[thread.id]);
  const unread = hasNews(thread, threads, seen);
  const { tone, label } = rowTone(thread, threads, seen);
  const mark = agentMark(plugins, thread.provider);
  const indent = Math.min(depth, MAX_INDENT);
  const over = drag?.over?.target === thread.id ? drag.over : null;
  const landing = over && drag?.drop && "parent" in drag.drop ? over.zone : null;
  const status: RowStatus | null = thread.review
    ? { text: reviewLine(thread, threads, size, kept), tone: tone === "waiting" || tone === "failed" ? tone : "quiet" }
    : rowStatus(thread, unread);
  const parent = children > 0;
  const child = depth > 0;
  // A child always names where it works: its agent is often in another repository than its parent's.
  const chip = child || showsProjectLabel(thread, place);
  const dot = dotX(indent);
  const left = dot - (parent ? CHEVRON : 0);
  return (
    <div
      data-thread-id={thread.id}
      data-group={groupKey ?? undefined}
      className={cn(
        "relative select-none [-webkit-touch-callout:none] pointer-fine:touch-none",
        branch ? "pt-2" : "pt-0.5",
        drag?.id === thread.id && "opacity-40",
        landing === "into" && "rounded-md bg-primary/15 outline outline-1 outline-primary",
      )}
      onPointerDown={onPointerDown}
    >
      {landing === "beside" && (
        <span
          aria-hidden
          className="pointer-events-none absolute right-1 bottom-0 z-10 h-0.5 rounded bg-primary"
          style={{ left: `${left}px` }}
        />
      )}
      {/* A family's line runs down from under its parent's dot. */}
      {Array.from({ length: indent }, (_, level) => (
        <span
          key={level}
          aria-hidden
          className="pointer-events-none absolute inset-y-0 border-l border-foreground/20"
          style={{ left: `${dotX(level) + DOT / 2 - 0.5}px` }}
        />
      ))}
      {/* A long press on a phone opens the same menu as a right click. */}
      <ThreadMenu
        thread={thread}
        render={
          <button
            className={cn(
              "thread-row flex h-8 w-full min-w-0 items-center gap-1.5 rounded-md pr-1.5 text-left narrow:h-touch",
              "outline-none hover:bg-foreground/6 focus-visible:ring-2 focus-visible:ring-ring/50",
              parent && "bg-foreground/4",
              selected && "selected bg-foreground/10 hover:bg-foreground/10",
              thread.archived && "archived",
              child && "child",
            )}
            style={{ paddingLeft: `${dot}px` }}
            aria-current={selected ? "true" : undefined}
            onClick={() => {
              if (!wasDragged()) store().select(thread.id);
            }}
          />
        }
      >
        <StatusDot tone={tone} title={label} />
        <RowTitle thread={thread} status={status} mark={mark} now={now}>
          <span
            className={cn(
              "min-w-0 flex-1 truncate text-compact",
              parent && "font-medium",
              unread && "font-semibold",
              child && !unread && !selected && "text-foreground/80",
            )}
          >
            {threadTitle(thread)}
          </span>
        </RowTitle>
        <ThreadBadges thread={thread} className="inline-flex shrink-0 items-center gap-1.5" />
        {pinned && <PinIcon aria-label="Pinned" className="size-3 flex-none text-faint" />}
        {chip && <RepoChip thread={thread} />}
        {(child || !parent) && <AgentMark mark={mark} />}
        {parent ? (
          <FamilyCount row={row} />
        ) : (
          !child && (
            <span className="min-w-[3ch] flex-none text-right text-count text-muted-foreground tabular-nums">
              {relativeTime(thread.updated_at, now)}
            </span>
          )
        )}
      </ThreadMenu>
      {parent && <FamilyToggle row={row} left={left} />}
    </div>
  );
}

/** What a single line has no room for: the whole title, what the agent is doing, when it last did. */
function RowTitle({
  thread,
  status,
  mark,
  now,
  children,
}: {
  thread: Thread;
  status: RowStatus | null;
  mark: Mark;
  now: number;
  children: ReactElement;
}) {
  const ago = relativeTime(thread.updated_at, now);
  const tone = status && { waiting: "text-info", failed: "text-destructive", quiet: "opacity-80" }[status.tone];
  return (
    <Tooltip>
      <TooltipTrigger render={children} />
      <TooltipContent side="right" className="max-w-80 flex-col items-start gap-0.5">
        <span className="break-words">{threadTitle(thread)}</span>
        {status && <span className={cn("break-words", tone)}>{status.text}</span>}
        <span className="opacity-70">
          {mark.name} · active {ago === "now" ? "now" : `${ago} ago`}
        </span>
      </TooltipContent>
    </Tooltip>
  );
}

function AgentMark({ mark }: { mark: Mark }) {
  return (
    <Tooltip>
      <TooltipTrigger render={<span className="inline-flex flex-none text-muted-foreground" />}>
        <AgentMarkView mark={mark} />
      </TooltipTrigger>
      <TooltipContent side="right">{mark.name}</TooltipContent>
    </Tooltip>
  );
}

/** Folded, it counts every hidden descendant and shows their most pressing state, so a
 *  child asking for an answer is not lost under a collapsed parent. */
function FamilyCount({ row }: { row: TreeRow }) {
  const { children, collapsed, hidden, hiddenAttention } = row;
  const pressing = collapsed ? pressingOf(hiddenAttention) : null;
  const count = collapsed ? hidden : children;
  return (
    <span
      className="inline-flex flex-none items-center gap-1 text-xs text-muted-foreground tabular-nums"
      title={`${plural(count, "thread")} it started${pressing ? `\nAmong them: ${attentionLabel[pressing].toLowerCase()}` : ""}`}
    >
      {pressing && <StatusDot tone={attentionTone[pressing]} className="size-1.5" />}
      <GitForkIcon aria-hidden className="size-3" />
      {count}
    </span>
  );
}

function pressingOf(attention: TreeRow["hiddenAttention"]) {
  return attention && attention !== "idle" && attention !== "archived" ? attention : null;
}

/** Outside the row's button, so a click folds the family rather than opening the thread. */
function FamilyToggle({ row, left }: { row: TreeRow; left: number }) {
  const { thread, children, collapsed, hidden } = row;
  const label = `${collapsed ? "Show" : "Hide"} ${plural(collapsed ? hidden : children, "thread")} it started`;
  return (
    <span className="pointer-events-none absolute bottom-0 flex h-8 items-center narrow:h-touch" style={{ left: `${left - 3}px` }}>
      <Button
        variant="ghost"
        size="icon-xs"
        className="pointer-events-auto size-5 touch-hit text-muted-foreground hover:bg-transparent hover:text-foreground aria-expanded:bg-transparent aria-expanded:text-muted-foreground dark:hover:bg-transparent"
        aria-label={label}
        aria-expanded={!collapsed}
        title={label}
        // A press on the toggle is not the start of dragging its row.
        onPointerDown={(event) => event.stopPropagation()}
        onClick={() => store().toggleCollapsed(thread.id)}
      >
        <ChevronRightIcon
          aria-hidden
          className={cn("size-3.5 transition-transform duration-150 motion-reduce:transition-none", !collapsed && "rotate-90")}
        />
      </Button>
    </span>
  );
}
