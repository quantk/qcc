import { ListCollapseIcon } from "lucide-react";
import { type ReactNode, createContext } from "react";

import type { ItemEntry } from "../../state/timeline";
import { type StepGroup, shownSteps, stepsSummary } from "../../state/traceGroups";
import { ItemTrace, PictureStrip } from "../../ui/kit";

/** Whether an item is drawn as a step of a folded run. */
export const InStepGroup = createContext(false);

/**
 * A run of finished steps on one line, counted by kind, unfolding into the steps as the
 * timeline draws them. Open while the agent may still add to it; folded once it answers.
 */
export function StepGroupTrace(props: { group: StepGroup; step: (entry: ItemEntry) => ReactNode }) {
  const { group } = props;
  const { title, detail } = stepsSummary(group.counts);
  const reads = group.entries.flatMap(({ item, ts }) =>
    item.type === "fileRead" ? [{ path: item.path, stamp: ts }] : [],
  );
  return (
    <div className="flex min-w-0 flex-col">
      <ItemTrace
        icon={<ListCollapseIcon />}
        // The breakdown is what gives way on a narrow screen, not the count or the time.
        title={
          <>
            {title}
            {detail && <span className="text-faint"> · {detail}</span>}
          </>
        }
        hint={detail ? `${title} · ${detail}` : title}
        status="completed"
        timing={group.timing}
        open={group.live}
      >
        <InStepGroup value={true}>
          <div className="flex min-w-0 flex-col gap-2">{shownSteps(group).map(props.step)}</div>
        </InStepGroup>
      </ItemTrace>
      <PictureStrip reads={reads} />
    </div>
  );
}
