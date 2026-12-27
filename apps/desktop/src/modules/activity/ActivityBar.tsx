import {
  ChevronDownIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  CircleStopIcon,
  GitBranchIcon,
  GitForkIcon,
  HourglassIcon,
  LayersIcon,
  ShieldIcon,
  SquareIcon,
  XIcon,
} from "lucide-react";
import { type ReactNode, useCallback, useMemo, useState } from "react";

import type { AgentWait, Thread } from "../../api/protocol.gen";
import { store, useApp } from "../../state/store";
import { taskLabel, waitStop } from "../../state/stops";
import {
  type Activity,
  type ActivityInput,
  activityThreads,
  activityTiming,
  activityTitle,
  activityTone,
  type BackgroundWait,
  backgroundActivities,
  isDismissible,
  summarize,
} from "../../state/subthreads";
import { kindName, whenText } from "../../state/waits";
import type { ThreadContext } from "../../ui/registry";
import { elapsed } from "../../util/format";
import { useNow } from "../../util/useNow";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";
import { StopButton } from "../../ui/kit";
import { Button } from "@/components/ui/button";
import { revealEntry } from "../../state/threadNotes";
import { Segments, toneText } from "../subthreads/Progress";
import { SubthreadRow } from "../subthreads/SubthreadsTrace";
import { WAIT_ICONS } from "./waitIcons";

// Failures the user put away, per thread, while the window lives: a failure stays until
// then, and coming back to the thread should not bring it back.
const dismissedByThread = new Map<string, Set<string>>();

function useDismissed(threadId: string): [ReadonlySet<string>, (key: string) => void] {
  const [, redraw] = useState(0);
  const dismissed = dismissedByThread.get(threadId) ?? EMPTY;
  const dismiss = useCallback(
    (key: string) => {
      const next = new Set(dismissedByThread.get(threadId) ?? []);
      next.add(key);
      dismissedByThread.set(threadId, next);
      redraw((count) => count + 1);
    },
    [threadId],
  );
  return [dismissed, dismiss];
}

const EMPTY: ReadonlySet<string> = new Set();

/** For the block's `when`, outside React: the same rules the bar draws by. */
export function activitiesNow(context: ThreadContext, threads: ActivityInput["threads"]): Activity[] {
  if (!context.timeline || context.thread.archived) return [];
  return backgroundActivities({
    thread: context.thread,
    entries: context.timeline.entries,
    threads,
    now: Date.now(),
    dismissed: dismissedByThread.get(context.thread.id),
  });
}

function useActivities(context: ThreadContext): { activities: Activity[]; now: number; dismiss: (key: string) => void } {
  const threads = useApp((state) => state.threads);
  const [dismissed, dismiss] = useDismissed(context.thread.id);
  // Every second: the clocks, and a completed wait that goes after a few seconds.
  const now = useNow(1000);
  const entries = context.timeline?.entries;
  const activities = useMemo(
    () =>
      entries && !context.thread.archived
        ? backgroundActivities({ thread: context.thread, entries, threads, now, dismissed })
        : [],
    [context.thread, entries, threads, now, dismissed],
  );
  return { activities, now, dismiss };
}

function ActivityIcon({ activity, className }: { activity: Activity; className?: string }) {
  const tone = activityTone(activity);
  const color = toneText[tone];
  const props = { "aria-hidden": true, className: cn("size-4 shrink-0", color, className) };
  if (tone === "failed") return <CircleAlertIcon {...props} />;
  switch (activity.kind) {
    case "spawn":
      return <GitForkIcon {...props} />;
    case "wait":
      if (tone === "attention") return <CircleAlertIcon {...props} />;
      if (tone === "done") return <CircleCheckIcon {...props} />;
      if (tone === "muted") return <CircleStopIcon {...props} />;
      return <HourglassIcon {...props} />;
    case "environment":
      return <GitBranchIcon {...props} />;
    case "interaction":
      return <ShieldIcon {...props} />;
    case "background": {
      if (activity.waits.length > 1) return <LayersIcon {...props} />;
      const Icon = WAIT_ICONS[activity.waits[0]!.wait.kind];
      return <Icon {...props} />;
    }
    case "stopped":
      return <SquareIcon {...props} className={cn(props.className, "size-3 fill-current")} />;
  }
}

/** The agent's background tasks behind an activity. */
function tasksOf(activity: Activity): readonly AgentWait[] {
  if (activity.kind === "background") return activity.waits.map(({ wait }) => wait);
  return activity.kind === "wait" ? activity.tasks : [];
}

function nameOf(task: AgentWait): string {
  return taskLabel(task) || kindName(task.kind).toLowerCase();
}

/** Stops what the line stands for: the one task, or all that can be stopped. */
function StopActivity({ activity, thread }: { activity: Activity; thread: Thread }) {
  const tasks = tasksOf(activity);
  const stoppable = tasks.filter((task) => waitStop(task, thread)?.stopping === false);
  if (stoppable.length === 0) return null;
  const stop = () => {
    for (const task of stoppable) void store().stopTask(thread.id, task.id, nameOf(task));
  };
  if (activity.kind === "wait") return <StopButton what="waiting; the subthreads go on" onStop={stop} />;
  if (tasks.length === 1) return <StopButton what={nameOf(tasks[0]!)} onStop={stop} />;
  // Where only one of them can be stopped, its own row does it.
  if (stoppable.length === 1) return null;
  return (
    <Button variant="outline" size="xs" onClick={stop} title={`Stop ${stoppable.length} background tasks`}>
      Stop all
    </Button>
  );
}

/** What stands on the right of the bar: progress for threads, else a time or a word. */
function ActivityMeta({ activity, thread, now }: { activity: Activity; thread: Thread; now: number }) {
  const threads = activityThreads(activity);
  // Several tasks have a clock each, in their rows.
  const timing = activity.kind === "background" && activity.waits.length > 1 ? null : activityTiming(activity);
  const tasks = tasksOf(activity);
  const stopping = tasks.length > 0 && tasks.every((task) => waitStop(task, thread)?.stopping);
  const time = timing ? elapsed((timing.endedAt ?? now) - timing.startedAt) : null;
  let progress: ReactNode = null;
  if (activity.kind === "spawn" || activity.kind === "wait") {
    const summary = summarize(threads, activity.kind === "spawn" ? activity.pending : activity.unknown);
    progress = (
      <>
        <Segments segments={summary.segments} />
        {activity.kind === "wait" && (
          <span className="tabular-nums">
            {summary.finished}/{summary.total}
          </span>
        )}
      </>
    );
  }
  const word =
    activity.kind === "interaction"
      ? activity.approvals > 0
        ? "Review"
        : "Answer"
      : activity.kind === "environment" && activity.state === "failed"
        ? "Details"
        : null;
  const tail = stopping ? "Stopping…" : (time ?? word);
  return (
    <span className="flex shrink-0 items-center gap-2 text-meta text-muted-foreground">
      {progress}
      {progress && tail && <span aria-hidden className="h-3.5 w-px bg-border" />}
      {tail && <span className="tabular-nums">{tail}</span>}
    </span>
  );
}

function WaitRow({ background, thread, now }: { background: BackgroundWait; thread: Thread; now: number }) {
  const { wait, command, entryKey, startedAt } = background;
  const Icon = WAIT_ICONS[wait.kind];
  const stop = waitStop(wait, thread);
  const label = taskLabel(wait) || command;
  const when = stop?.stopping
    ? "Stopping…"
    : whenText(wait, now) || (startedAt !== undefined ? elapsed(now - startedAt) : "");
  const content = (
    <>
      <Icon aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="shrink-0 text-muted-foreground">{kindName(wait.kind)}</span>
      <span className="min-w-0 truncate" title={command ?? wait.label}>
        {label}
      </span>
      {when && <span className="ml-auto shrink-0 text-xs text-muted-foreground tabular-nums">{when}</span>}
    </>
  );
  const line = "flex min-h-7 min-w-0 flex-1 items-center gap-2 px-2 py-1";
  return (
    <li className={cn("flex min-w-0 items-center rounded-md pr-1 has-[button]:hover:bg-muted", stop?.stopping && "opacity-60")}>
      {/* Only what the timeline has an entry for leads there. */}
      {entryKey ? (
        <button
          data-slot="activity-action"
          type="button"
          className={cn(line, "rounded-md text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50")}
          onClick={() => revealEntry(thread.id, entryKey, { open: true })}
          title="Show in the timeline"
        >
          {content}
        </button>
      ) : (
        <div className={line}>{content}</div>
      )}
      {stop && !stop.stopping && (
        <StopButton quiet what={nameOf(wait)} onStop={() => void store().stopTask(thread.id, stop.id, nameOf(wait))} />
      )}
    </li>
  );
}

function ActivityDetails({ activity, thread, now }: { activity: Activity; thread: Thread; now: number }) {
  switch (activity.kind) {
    case "spawn":
    case "wait": {
      const threads = activityThreads(activity);
      const unseen = activity.kind === "spawn" ? activity.pending : activity.unknown;
      return (
        <ul className="flex flex-col">
          {threads.map((child) => (
            <li key={child.id}>
              <SubthreadRow thread={child} now={now} compact />
            </li>
          ))}
          {unseen > 0 && (
            <li className="px-2 py-1 text-muted-foreground">
              {activity.kind === "spawn" ? `${unseen} still being created…` : `${unseen} not listed here`}
            </li>
          )}
        </ul>
      );
    }
    case "background":
      return (
        <ul className="flex flex-col">
          {activity.waits.map((background) => (
            <WaitRow key={`${background.wait.kind}:${background.wait.id}`} background={background} thread={thread} now={now} />
          ))}
        </ul>
      );
    case "stopped":
      return (
        <ul className="flex flex-col">
          {activity.tasks.map((task) => (
            <li key={task.id} className="flex min-w-0 items-center gap-2 px-2 py-1">
              <span className="shrink-0 text-muted-foreground">{kindName(task.kind)}</span>
              <span className="min-w-0 truncate" title={task.label}>
                {taskLabel(task)}
              </span>
            </li>
          ))}
        </ul>
      );
    case "environment":
      return (
        <p className="px-2 py-1 text-muted-foreground">
          {activity.state === "failed"
            ? "The thread's worktree could not be prepared; the next message tries again."
            : `Making a worktree for this thread from ${thread.environment?.source_dir ?? "its folder"}.`}
        </p>
      );
    case "interaction":
      return (
        <ul className="flex flex-col">
          {(thread.pending_interactions ?? []).map((pending) => (
            <li key={pending.id} className="truncate px-2 py-1">
              {pending.request.type === "approval" ? pending.request.title : "A question for you, in the timeline"}
            </li>
          ))}
        </ul>
      );
  }
}

const HEARS_LATER = "the agent will know with your next message";

/** What the user can do about an activity besides unfolding it. */
function ActivityActions({ activity, thread, dismiss }: { activity: Activity; thread: Thread; dismiss: (key: string) => void }) {
  return (
    <>
      <StopActivity activity={activity} thread={thread} />
      {activity.kind === "stopped" && (
        <Button size="xs" onClick={() => void store().reportStopped(thread.id)} title="Send the agent a message about it now">
          Tell agent now
        </Button>
      )}
      {isDismissible(activity) && (
        <Button
          variant="ghost"
          size="icon-xs"
          className="text-muted-foreground"
          onClick={() => dismiss(activity.key)}
          title="Dismiss"
          aria-label="Dismiss"
        >
          <XIcon className="size-3.5!" />
        </Button>
      )}
    </>
  );
}

/**
 * A line over the composer for what goes on in the background — threads being started or
 * waited on, a worktree being made, the agent's own background tasks — that unfolds into
 * the details. The most pressing activity leads; the others are counted and listed unfolded.
 */
export function ActivityBar(context: ThreadContext) {
  const { activities, now, dismiss } = useActivities(context);
  const { thread } = context;
  const [open, setOpen] = useState(false);
  const lead = activities[0];
  if (!lead) return null;
  const more = activities.length - 1;
  const title = activityTitle(lead);
  const line = (
    <>
      <span className="flex size-4 shrink-0 items-center justify-center">
        <ActivityIcon activity={lead} />
      </span>
      <span className="flex min-w-0 flex-1 items-baseline gap-x-1.5 @max-3xl/activity:flex-col">
        <span className="max-w-full min-w-0 truncate text-foreground" title={title}>
          {title}
        </span>
        {lead.kind === "stopped" && (
          <span className="min-w-0 flex-1 truncate text-muted-foreground @max-3xl/activity:flex-none @max-3xl/activity:text-meta @max-3xl/activity:whitespace-normal">
            <span className="@max-3xl/activity:hidden">· </span>
            {HEARS_LATER}
          </span>
        )}
      </span>
    </>
  );
  const row = "flex min-h-9 min-w-0 flex-1 items-center gap-2 py-1 pl-3 pr-1.5";
  // One stopped task has nothing to unfold: the line says it all.
  const folds = more > 0 || lead.kind !== "stopped" || lead.tasks.length > 1;
  return (
    <Collapsible open={open && folds} onOpenChange={setOpen} className="@container/activity rounded-lg border bg-card text-compact">
      <div className="flex min-h-[38px] min-w-0 items-center gap-1 pr-1.5">
        {folds ? (
          <CollapsibleTrigger
            className={cn(row, "rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50")}
            aria-label={`${title}: ${open ? "hide" : "show"} details`}
          >
            {line}
            {more > 0 && <span className="shrink-0 text-meta text-muted-foreground">+{more}</span>}
            <ActivityMeta activity={lead} thread={thread} now={now} />
          </CollapsibleTrigger>
        ) : (
          <div className={row}>{line}</div>
        )}
        <ActivityActions activity={lead} thread={thread} dismiss={dismiss} />
        {folds && (
          // The line itself says the same to a keyboard and a screen reader.
          <button type="button" data-slot="activity-action" tabIndex={-1} aria-hidden className="flex size-6 shrink-0 items-center justify-center" onClick={() => setOpen(!open)}>
            <ChevronDownIcon
              className={cn("size-4 text-muted-foreground transition-transform duration-(--motion-fast)", open && "rotate-180")}
            />
          </button>
        )}
      </div>
      <CollapsibleContent>
        <div className="flex max-h-64 flex-col gap-2 overflow-y-auto border-t p-1.5">
          {activities.map((activity) => (
            <section key={activity.key} className="flex min-w-0 flex-col">
              {activities.length > 1 && (
                <h4 className="flex min-h-7 items-center gap-1.5 pr-1 pl-2 text-meta font-medium text-muted-foreground">
                  <ActivityIcon activity={activity} className="size-3.5" />
                  <span className="mr-auto truncate">
                    {activityTitle(activity)}
                    {activity.kind === "stopped" && <span className="font-normal"> · {HEARS_LATER}</span>}
                  </span>
                  {activity !== lead && <ActivityActions activity={activity} thread={thread} dismiss={dismiss} />}
                </h4>
              )}
              <ActivityDetails activity={activity} thread={thread} now={now} />
            </section>
          ))}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}

/** Moved beside the composer as a chip: the lead activity, short. */
export function ActivitySummary(context: ThreadContext) {
  const { activities } = useActivities(context);
  const lead = activities[0];
  if (!lead) return null;
  return (
    <>
      <ActivityIcon activity={lead} /> {activityTitle(lead)}
    </>
  );
}
