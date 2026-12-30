import { CircleAlertIcon, ListCollapseIcon, LoaderCircleIcon } from "lucide-react";
import { type ReactNode, createContext, useMemo } from "react";

import type { Thread } from "../../api/protocol.gen";
import { currentStep, silenceLabel, stepAction, stepWords, watchedSilence } from "../../state/liveSteps";
import { findProvider } from "../../state/selectors";
import { useApp } from "../../state/store";
import type { ItemEntry } from "../../state/timeline";
import {
  type MarkText,
  type StepGroup,
  inProgress,
  markTexts,
  shownSteps,
  stepCount,
  stepFailed,
  stepsSummary,
} from "../../state/traceGroups";
import { Duration, ItemTrace, PictureStrip } from "../../ui/kit";
import { TraceCode } from "@/components/ui/trace";
import { cn } from "@/lib/utils";
import { useSilenceClock } from "./useSilenceClock";

/** Whether an item is drawn as a step of a group. */
export const InStepGroup = createContext(false);

/** Whether steps show what they hold without being asked: the user wants to see the work as it goes. */
export const UnfoldSteps = createContext(false);

/**
 * All the agent did between two replies, on one line that unfolds into the steps as the timeline
 * draws them. While the agent is at it, what it does now is under the line.
 */
export function StepGroupTrace(props: { group: StepGroup; thread: Thread; step: (entry: ItemEntry) => ReactNode }) {
  const { group, thread, step } = props;
  const pictures = useMemo(
    () =>
      group.entries.flatMap(({ item, ts }) =>
        item.type === "fileRead" && item.status === "completed" ? [{ path: item.path, stamp: ts }] : [],
      ),
    [group.entries],
  );
  const steps = group.steps > 0 ? <Steps group={group} step={step} /> : null;
  return (
    <div className="flex min-w-0 flex-col">
      {group.phase === "done" ? (
        <DoneSteps group={group}>{steps}</DoneSteps>
      ) : (
        <LiveSteps group={group} thread={thread}>
          {steps}
        </LiveSteps>
      )}
      <PictureStrip reads={pictures} />
    </div>
  );
}

/** A component of its own, so that nothing is made of the steps while they are folded. */
function Steps({ group, step }: { group: StepGroup; step: (entry: ItemEntry) => ReactNode }) {
  const expand = useApp((state) => state.desktop.expand_steps ?? false);
  return (
    <InStepGroup value={true}>
      <UnfoldSteps value={expand && group.phase !== "done"}>
        <div className="flex min-w-0 flex-col gap-2">{shownSteps(group).map(step)}</div>
      </UnfoldSteps>
    </InStepGroup>
  );
}

const TONES: Record<MarkText["tone"], string> = { bad: "text-destructive", running: "text-primary", quiet: "" };

/** `head` and `tail` always show; on a narrow screen `middle` is what gives way. */
function StepsLine(props: { head: ReactNode; middle?: string | null; tail?: ReactNode }) {
  return (
    <span className="flex min-w-0 gap-2">
      <span className="shrink-0">{props.head}</span>
      <span className="flex min-w-0 text-faint tabular-nums">
        {props.middle && <span className="truncate">{props.middle}</span>}
        {props.tail && <span className="shrink-0 whitespace-pre">{props.tail}</span>}
      </span>
    </span>
  );
}

function DoneSteps({ group, children }: { group: StepGroup; children: ReactNode }) {
  const { title, detail } = stepsSummary(group.counts);
  const marks = markTexts(group.marks);
  const dot = (index: number) => (index > 0 || detail ? " · " : "");
  return (
    <ItemTrace
      icon={<ListCollapseIcon />}
      title={
        <StepsLine
          head={title}
          middle={detail}
          tail={
            <>
              {marks.map(({ text, tone }, index) => (
                <span key={text}>
                  {dot(index)}
                  <span className={TONES[tone]}>{text}</span>
                </span>
              ))}
              <Duration timing={group.timing} running={false} prefix={dot(marks.length)} />
            </>
          }
        />
      }
      hint={[title, detail, ...marks.map(({ text }) => text)].filter(Boolean).join(" · ")}
      status="completed"
    >
      {children}
    </ItemTrace>
  );
}

function LiveSteps({ group, thread, children }: { group: StepGroup; thread: Thread; children: ReactNode }) {
  const expand = useApp((state) => state.desktop.expand_steps ?? false);
  const step = currentStep(group.entries);
  const printed = useApp((state) => (step ? state.outputs[thread.id]?.[step.item.id] : undefined));
  const heardAt = useApp((state) => state.timelines[thread.id]?.heardAt);
  const tellsOutput = useApp((state) => findProvider(state.allPlugins, thread.provider)?.capabilities.live_output ?? false);
  const waiting = group.phase === "waiting";
  // qcc makes the worktree before the agent has the message.
  const preparing = thread.environment?.state === "pending";
  const watched =
    waiting || preparing
      ? null
      : watchedSilence({ step, elsewhere: group.elsewhere, printedAt: printed?.at, tellsOutput, heardAt });
  const now = useSilenceClock(watched);
  const silent = watched && silenceLabel(watched.since, watched.limit, now);
  const lost = silent !== null && watched?.of === "agent";
  const count = group.steps > 0 ? stepCount(group.steps) : null;
  return (
    <ItemTrace
      icon={
        waiting || lost ? (
          <CircleAlertIcon className={waiting ? "text-info" : "text-primary"} />
        ) : (
          <LoaderCircleIcon className="animate-spin text-primary motion-reduce:animate-none" />
        )
      }
      title={
        <StepsLine
          head={
            waiting ? (
              <span className="text-info">Waiting for your answer</span>
            ) : lost ? (
              <span className="text-primary">Nothing from the agent for {silent}</span>
            ) : (
              "Working"
            )
          }
          middle={count}
          tail={
            !waiting &&
            !lost && (
              <>
                <Duration timing={group.timing} running prefix={count ? " · " : undefined} />
                {silent && (
                  <>
                    {" · "}
                    <span className="text-primary">no output for {silent}</span>
                  </>
                )}
              </>
            )
          }
        />
      }
      status="completed"
      open={expand}
      // The card under it says what is asked.
      glimpse={!waiting && <CurrentStep step={step} thread={thread} printed={printed?.text} />}
    >
      {children}
    </ItemTrace>
  );
}

/** Always as high as its two lines, so that what is below does not jump as output comes and goes. */
function CurrentStep({ step, thread, printed }: { step: ItemEntry | undefined; thread: Thread; printed: string | undefined }) {
  const words = useMemo(() => step && stepWords(step.item, printed), [step, printed]);
  const action = step && stepAction(step.item, thread.cwd);
  return (
    <div
      data-slot="current-step"
      className={cn(
        "ml-[calc(--spacing(2)-1px)] flex min-w-0 flex-col gap-0.5 border-l pl-4 text-(length:--timeline-step-text)",
        !step && "border-transparent",
      )}
    >
      <div
        className={cn(
          "min-h-[1lh] truncate text-muted-foreground",
          step && inProgress(step) && "shimmer motion-reduce:shimmer-none",
          step && stepFailed(step) && "text-destructive",
        )}
        title={action?.code}
      >
        {action?.text} {action?.code && <TraceCode>{action.code}</TraceCode>}
      </div>
      <div className="min-h-[1lh] truncate text-faint">{words && <TraceCode>{words}</TraceCode>}</div>
    </div>
  );
}
