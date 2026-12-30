import { useMemo } from "react";

import type { Thread } from "../../api/protocol.gen";
import type { ItemEntry } from "../../state/timeline";
import { type TimelineRow, groupSteps } from "../../state/traceGroups";
import { Remembered } from "../../ui/kit";
import { ItemView } from "../timeline/ItemView";
import { StepGroupTrace } from "../timeline/StepGroup";

/** What an agent did. `working`: what runs now is said elsewhere, so it is left out. */
export function AgentSteps(props: {
  steps: readonly ItemEntry[];
  thread: Thread;
  working: boolean;
  /** What is unfolded in it, which outlives its row scrolling away. */
  memory: Map<string, unknown>;
}) {
  const { steps, thread, working, memory } = props;
  const rows = useMemo(() => {
    const over = working ? steps.filter(({ item }) => item.status !== "pending") : steps;
    return groupSteps(over, { live: false });
  }, [steps, working]);
  return rows.map((row) => (
    <Remembered key={row.key} memory={memory} entryKey={`${thread.id}/${row.key}`}>
      <StepRow row={row} thread={thread} />
    </Remembered>
  ));
}

function StepRow({ row, thread }: { row: TimelineRow; thread: Thread }) {
  if (row.kind === "steps") return <StepGroupTrace group={row} thread={thread} step={(entry) => <ItemView key={entry.key} entry={entry} thread={thread} />} />;
  return row.kind === "item" ? <ItemView entry={row} thread={thread} /> : null;
}
