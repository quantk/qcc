import { ArrowRightIcon, ArrowUpRightIcon, ChevronRightIcon, HourglassIcon } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef } from "react";

import type { Thread } from "../../api/protocol.gen";
import { runningModelLabel } from "../../state/models";
import { agentMark, providerName, threadTitle } from "../../state/selectors";
import { store, useApp } from "../../state/store";
import {
  type CommandItem,
  type SpawnStep,
  backgroundWait,
  blockText,
  countParts,
  groupTiming,
  isSettled,
  lastAction,
  spawnedThreads,
  subthreadState,
  subthreadStateLabel,
  subthreadTiming,
  summarize,
  waitedIds,
} from "../../state/subthreads";
import { showThreadBlock, useBlockSlot } from "../../ui/blocks";
import { AgentMarkView, CommandTrace, ItemTrace, RememberedScope, RepoChip, useKeepInPlace, useRemembered } from "../../ui/kit";
import { elapsed, plural } from "../../util/format";
import { useNow } from "../../util/useNow";
import type { Timing } from "../../state/durations";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";
import { stopStep } from "../timeline/stopStep";
import { PhaseIcon, Segments, StateDot, phaseText, stateText } from "./Progress";

/** The Agents tab's block id (`modules/lineage`), where "View all subthreads" leads. */
const AGENTS = "agents";

function useClock(running: boolean): number {
  return useNow(running ? 1000 : null);
}

function span(timing: { startedAt: number; endedAt?: number }, now: number): string {
  return elapsed((timing.endedAt ?? now) - timing.startedAt);
}

/** Asks for the model names of the agents shown, so a row says `Haiku` rather than `haiku`. */
function useModelNames(threads: readonly Thread[], wanted: boolean) {
  const providers = useMemo(() => [...new Set(threads.map((thread) => thread.provider))].join("\u0000"), [threads]);
  useEffect(() => {
    if (!wanted || !providers) return;
    for (const provider of providers.split("\u0000")) void store().loadModels(provider);
  }, [wanted, providers]);
}

export function SubthreadRow({ thread, now, compact }: { thread: Thread; now: number; compact?: boolean }) {
  const plugins = useApp((state) => state.allPlugins);
  const models = useApp((state) => state.models[thread.provider]?.items ?? NO_MODELS);
  const state = subthreadState(thread);
  const timing = subthreadTiming(thread);
  const agent = providerName(plugins, thread.provider);
  const model = thread.model || thread.session_model ? runningModelLabel(models, thread) : null;
  const title = threadTitle(thread);
  if (compact) {
    return (
      <button
        data-slot="subthread-action"
        type="button"
        className="flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-1 text-left hover:bg-muted"
        onClick={() => store().select(thread.id)}
        title={`Open ${title}`}
      >
        <StateDot state={state} />
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <span className={cn("shrink-0 text-xs", stateText[state])}>{subthreadStateLabel[state]}</span>
        <span className="w-12 shrink-0 text-right text-xs text-muted-foreground tabular-nums">{span(timing, now)}</span>
      </button>
    );
  }
  return (
    <button
      data-slot="subthread-action"
      type="button"
      className="group/row flex w-full min-w-0 items-start gap-3 px-3 py-2.5 text-left transition-colors duration-(--motion-fast) hover:bg-foreground/[0.03]"
      onClick={() => store().select(thread.id)}
      title={`Open ${title}`}
    >
      <AgentMarkView mark={agentMark(plugins, thread.provider)} className="mt-0.5 text-muted-foreground" />
      <span className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="flex min-w-0 items-center gap-2">
          <span className="min-w-0 flex-1 truncate text-sm text-foreground">{title}</span>
          <ArrowUpRightIcon aria-hidden className="size-3.5 shrink-0 text-faint group-hover/row:text-foreground" />
        </span>
        <span className="flex min-w-0 items-center gap-1.5 text-meta text-muted-foreground">
          <span className="min-w-0 truncate">{model ? `${agent} · ${model}` : agent}</span>
          <RepoChip thread={thread} />
        </span>
        <span className="flex min-w-0 items-center gap-1.5 text-meta">
          <StateDot state={state} />
          <span className={stateText[state]}>{subthreadStateLabel[state]}</span>
          <span className="ml-auto shrink-0 text-muted-foreground tabular-nums">{span(timing, now)}</span>
        </span>
        <span className="truncate text-meta text-muted-foreground" title={lastAction(thread)}>
          {lastAction(thread)}
        </span>
      </span>
    </button>
  );
}

const NO_MODELS: readonly never[] = [];

/**
 * Spawn steps (one or several in a row) drawn as the threads they started: folded, a card
 * with the count, how they are doing and a segment each; unfolded, a row per thread that
 * opens it. When none of the threads can be found it draws `fallback`, the plain steps.
 */
export function SubthreadsTrace(props: { steps: readonly SpawnStep[]; thread: Thread; fallback: ReactNode }) {
  const known = useApp((state) => state.threads);
  const { threads, pending, startedAt } = useMemo(
    () => spawnedThreads(props.steps, props.thread.id, known),
    [props.steps, props.thread.id, known],
  );
  const summary = useMemo(() => summarize(threads, pending), [threads, pending]);
  const [open, setOpen] = useRemembered("subthreads-open", false);
  const keep = useKeepInPlace();
  const trigger = useRef<HTMLButtonElement>(null);
  const now = useClock(!summary.settled);
  const agentsSlot = useBlockSlot(AGENTS);
  useModelNames(threads, open);
  if (summary.total === 0) return <>{props.fallback}</>;

  const text = blockText(summary, threads);
  const timing = groupTiming(startedAt, threads, summary);
  const parts = countParts(summary, threads);
  const canOpenAgents = agentsSlot === "thread.tabs" || agentsSlot === "thread.panel";
  return (
    <Collapsible
      open={open}
      onOpenChange={(next) => {
        keep(trigger.current);
        setOpen(next);
      }}
      className="overflow-hidden rounded-lg border bg-card"
    >
      <CollapsibleTrigger
        ref={trigger}
        className="flex w-full min-w-0 flex-col gap-2.5 p-3 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
      >
        <span className="flex w-full min-w-0 items-center gap-3">
          <span className="flex size-8 flex-none items-center justify-center rounded-md bg-foreground/5">
            <PhaseIcon phase={summary.phase} className="size-[18px]" />
          </span>
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="truncate text-sm font-medium text-foreground">{text.title}</span>
            {summary.phase === "running" ? (
              <span className="flex min-w-0 flex-wrap items-center gap-x-3 text-meta">
                {parts.map((part) => (
                  <span key={part.state} className={cn("flex items-center gap-1.5", stateText[part.state])}>
                    <StateDot state={part.state} />
                    {part.text}
                  </span>
                ))}
              </span>
            ) : (
              <span className={cn("truncate text-meta", phaseText[summary.phase])}>{text.detail}</span>
            )}
          </span>
          <span className="shrink-0 text-meta text-muted-foreground tabular-nums">{span(timing, now)}</span>
          <ChevronRightIcon
            aria-hidden
            className={cn("size-4 shrink-0 text-muted-foreground transition-transform duration-(--motion-fast)", open && "rotate-90")}
          />
        </span>
        <Segments segments={summary.segments} wide />
      </CollapsibleTrigger>
      <CollapsibleContent>
        <ul className="flex flex-col divide-y border-t">
          {threads.map((child) => (
            <li key={child.id}>
              <SubthreadRow thread={child} now={now} />
            </li>
          ))}
          {summary.pending > 0 && (
            <li className="px-3 py-2.5 text-meta text-muted-foreground">
              Creating {plural(summary.pending, "more subthread")}…
            </li>
          )}
        </ul>
        <div className="flex items-center justify-between gap-2 border-t px-3 py-2 text-meta text-muted-foreground">
          <span className="tabular-nums">
            {summary.finished} of {summary.total} {summary.settled ? "finished" : "completed"}
          </span>
          {canOpenAgents && (
            <button
              data-slot="subthread-action"
              type="button"
              className="flex items-center gap-1 hover:text-foreground"
              onClick={() => showThreadBlock(AGENTS)}
            >
              View all subthreads <ArrowRightIcon aria-hidden className="size-3" />
            </button>
          )}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}

/**
 * `qcc thread wait` drawn as what it is: waiting for the threads to finish. A wait sent to
 * the background goes on after its command returned, as long as the agent says it waits on
 * that task; the output (each thread's state and last message) unfolds below.
 */
export function SubthreadsWaitTrace(props: { item: CommandItem; thread: Thread; timing?: Timing; stoppedAt?: number }) {
  const { item, thread, stoppedAt } = props;
  const known = useApp((state) => state.threads);
  const live = useApp((state) => state.outputs[thread.id]?.[item.id]);
  const ids = waitedIds(item.command) ?? [];
  const waited = ids.map((id) => known[id]).filter((child): child is Thread => !!child);
  const background = backgroundWait(item, thread.waits ?? []) !== undefined;
  const running = item.status === "pending" || background;
  const settled = waited.length > 0 && waited.every((child) => isSettled(subthreadState(child)));
  const timing = useMemo<Timing | undefined>(() => {
    if (!props.timing) return undefined;
    if (stoppedAt !== undefined) return { startedAt: props.timing.startedAt, endedAt: stoppedAt };
    if (running) return { startedAt: props.timing.startedAt };
    if (settled && props.timing.endedAt !== undefined && !/\s--any\b/.test(item.command)) {
      // Waiting on all of them is over when the last one settled; a wait sent to the
      // background returned long before that.
      const end = Math.max(...waited.map((child) => subthreadTiming(child).endedAt ?? child.updated_at));
      return { startedAt: props.timing.startedAt, endedAt: Math.max(end, props.timing.endedAt) };
    }
    return props.timing;
  }, [props.timing, stoppedAt, running, settled, waited, item.command]);
  const { stop, button } = stopStep({ item, thread, stoppedAt, what: "waiting; the subthreads go on" });
  const failed = stoppedAt === undefined && item.exit_code !== undefined && item.exit_code !== null && item.exit_code !== 0 && item.exit_code !== 124;
  const title = running
    ? "Waiting for subthreads to finish"
    : item.exit_code === 124 || stoppedAt !== undefined
      ? `Stopped waiting for ${plural(ids.length, "subthread")}`
      : `Waited for ${plural(ids.length, "subthread")}`;
  return (
    <ItemTrace
      icon={<HourglassIcon className={cn(running && "text-progress-running")} />}
      title={title}
      hint={item.command}
      status={running ? "pending" : item.status}
      failed={failed}
      stop={stop}
      timing={timing}
      actions={button}
    >
      <RememberedScope name="command">
        <CommandTrace
          command={item.command}
          output={item.output}
          source={{ item, thread: thread.id }}
          live={live}
          background={item.task?.background}
          exitCode={item.exit_code}
          status={item.status}
          stop={stop}
          timing={props.timing}
        />
      </RememberedScope>
    </ItemTrace>
  );
}
