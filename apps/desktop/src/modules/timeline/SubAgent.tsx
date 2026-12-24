import { BotIcon } from "lucide-react";
import { useMemo } from "react";

import type { Item, SubAgent, Thread } from "../../api/protocol.gen";
import type { Timing } from "../../state/durations";
import { spentLabels, subAgentState } from "../../state/subagents";
import type { ItemEntry } from "../../state/timeline";
import { ItemTrace, Markdown, RememberedScope } from "../../ui/kit";
import { ItemView } from "./ItemView";
import { stopStep } from "./stopStep";

function plural(count: number, one: string): string {
  return `${count} ${one}${count === 1 ? "" : "s"}`;
}

/**
 * A call that runs a sub-agent, folded to one line: what it was asked, how many steps it
 * took and whether it still runs. Unfolded, its log: the prompt, each step drawn as the
 * timeline draws it, and what it reported back.
 */
export function SubAgentTrace(props: {
  item: Extract<Item, { type: "tool" }>;
  subagent: SubAgent;
  thread: Thread;
  timing?: Timing;
  steps?: readonly ItemEntry[];
  stoppedAt?: number;
}) {
  const { item, subagent, thread, steps, stoppedAt } = props;
  const state = subAgentState(item, steps, thread.waits);
  // One in the background ran past its call: its time is up to its latest step.
  const lastStep = steps?.at(-1);
  const timing = useMemo<Timing | undefined>(() => {
    if (props.timing && stoppedAt !== undefined) return { startedAt: props.timing.startedAt, endedAt: stoppedAt };
    if (!props.timing || !state.background) return props.timing;
    return { startedAt: props.timing.startedAt, endedAt: state.running ? undefined : (lastStep?.endTs ?? lastStep?.ts) };
  }, [props.timing, state.background, state.running, lastStep, stoppedAt]);
  const { stop, button } = stopStep({ item, thread, stoppedAt, what: subagent.description || item.name });
  // Some agents do not report a sub-agent's steps: no count beats a count of none.
  const spent = spentLabels(subagent);
  const description = [
    state.steps > 0 && plural(state.steps, "step"),
    spent?.short,
    state.background && (state.running ? "in the background" : "ran in the background"),
  ]
    .filter(Boolean)
    .join(" · ");
  const report = item.status !== "pending" && !state.background ? item.output : null;
  return (
    <ItemTrace
      icon={<BotIcon />}
      title={
        <>
          {subagent.kind && <span className="font-medium">{subagent.kind}</span>}
          {subagent.kind && " "}
          {subagent.description || item.name}
        </>
      }
      hint={subagent.prompt ?? subagent.description}
      status={state.running ? "pending" : item.status}
      timing={timing}
      stop={stop}
      actions={button}
      description={spent ? <span title={`By the agent's count: ${spent.full}`}>{description}</span> : description}
    >
      <div className="flex min-w-0 flex-col gap-2">
        {subagent.prompt && (
          <div className="text-(length:--timeline-step-text) text-muted-foreground">
            <Markdown text={subagent.prompt} />
          </div>
        )}
        {(steps ?? []).map((entry) => (
          <RememberedScope key={entry.key} name={entry.key}>
            <ItemView entry={entry} thread={thread} />
          </RememberedScope>
        ))}
        {state.running && !steps?.length && <div className="text-(length:--timeline-step-text) text-muted-foreground">Starting…</div>}
        {report && (
          <div className="rounded-md bg-muted/50 px-3 py-2 text-foreground">
            <Markdown text={report} />
          </div>
        )}
      </div>
    </ItemTrace>
  );
}
