import { CircleAlertIcon, CircleCheckIcon, CircleStopIcon, GitForkIcon } from "lucide-react";

import type { ActivityTone, Segment, SubthreadState, SubthreadsPhase } from "../../state/subthreads";
import { cn } from "@/lib/utils";

export const segmentColor: Record<Segment, string> = {
  pending: "bg-foreground/15",
  starting: "bg-progress-running-segment",
  running: "bg-progress-running-segment",
  attention: "bg-progress-attention",
  completed: "bg-progress-done",
  failed: "bg-progress-failed",
  cancelled: "bg-progress-cancelled",
  idle: "bg-progress-cancelled",
};

export const stateText: Record<SubthreadState, string> = {
  starting: "text-progress-running",
  running: "text-progress-running",
  attention: "text-progress-attention",
  completed: "text-progress-done",
  failed: "text-progress-failed",
  cancelled: "text-muted-foreground",
  idle: "text-muted-foreground",
};

export const stateDot: Record<SubthreadState, string> = {
  starting: "bg-progress-running",
  running: "bg-progress-running",
  attention: "bg-progress-attention",
  completed: "bg-progress-done",
  failed: "bg-progress-failed",
  cancelled: "bg-progress-cancelled",
  idle: "bg-progress-cancelled",
};

export const toneText: Record<ActivityTone, string> = {
  running: "text-progress-running",
  attention: "text-progress-attention",
  done: "text-progress-done",
  failed: "text-progress-failed",
  muted: "text-muted-foreground",
};

export const phaseText: Record<SubthreadsPhase, string> = {
  spawning: "text-progress-running",
  running: "text-progress-running",
  attention: "text-progress-attention",
  completed: "text-progress-done",
  failed: "text-progress-failed",
  cancelled: "text-muted-foreground",
};

export function PhaseIcon({ phase, className }: { phase: SubthreadsPhase; className?: string }) {
  switch (phase) {
    case "completed":
      return <CircleCheckIcon aria-hidden className={cn("text-progress-done", className)} />;
    case "failed":
      return <CircleAlertIcon aria-hidden className={cn("text-progress-failed", className)} />;
    case "cancelled":
      return <CircleStopIcon aria-hidden className={cn("text-muted-foreground", className)} />;
    default:
      return <GitForkIcon aria-hidden className={cn("text-muted-foreground", className)} />;
  }
}

export function StateDot({ state, className }: { state: SubthreadState; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("inline-block size-1.5 flex-none rounded-full", stateDot[state], state === "running" && "animate-pulse", className)}
    />
  );
}

/**
 * A segment per task, colored by its state, so a glance tells how many are done and how
 * the rest are doing. `wide` stretches them over the row (the timeline); otherwise each is
 * a fixed small bar (the activity bar), and only the first `max` are drawn.
 */
export function Segments(props: { segments: readonly Segment[]; wide?: boolean; max?: number; className?: string }) {
  const { segments, wide } = props;
  const shown = wide ? segments : segments.slice(0, props.max ?? 12);
  return (
    <span aria-hidden className={cn("flex gap-[3px]", wide ? "w-full" : "flex-none", props.className)}>
      {shown.map((segment, index) => (
        <span
          key={index}
          className={cn(
            "transition-colors duration-(--motion-base)",
            wide ? "h-1 min-w-1 flex-1 rounded-full" : "h-[7px] w-[15px] rounded-xs",
            segmentColor[segment],
          )}
        />
      ))}
    </span>
  );
}
