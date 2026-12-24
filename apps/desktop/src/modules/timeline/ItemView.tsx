import { createContext, useContext, useMemo } from "react";

import type { Item, Thread } from "../../api/protocol.gen";
import type { Timing } from "../../state/durations";
import type { ItemEntry, Timeline } from "../../state/timeline";
import { DataTrace } from "../../ui/kit";
import { itemKey, useUi } from "../../ui/registry";

/** The steps of every sub-agent of the timeline shown, for the calls that run them. */
export const StepsContext = createContext<Timeline["steps"]>({});

function UnknownItem({ item, timing }: { item: Item; timing: Timing }) {
  return (
    <DataTrace
      title={item.type === "extension" ? item.kind : item.type}
      status={item.status}
      value={item}
      timing={timing}
    />
  );
}

export function ItemView({ entry, thread, turn }: { entry: ItemEntry; thread: Thread; turn?: Timing }) {
  const { item } = entry;
  const Renderer = useUi((snapshot) => snapshot.items.get(itemKey(item)));
  const steps = useContext(StepsContext)[item.id];
  const timing = useMemo(() => ({ startedAt: entry.ts, endedAt: entry.endTs }), [entry.ts, entry.endTs]);
  return Renderer ? (
    <Renderer item={item} thread={thread} timing={timing} turn={turn} steps={steps} stoppedAt={entry.stoppedTs} />
  ) : (
    <UnknownItem item={item} timing={timing} />
  );
}
