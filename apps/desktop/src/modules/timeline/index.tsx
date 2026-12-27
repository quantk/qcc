import { MessagesSquareIcon } from "lucide-react";

import type { UiModule } from "../../ui/registry";
import { Composer } from "./Composer";
import { CoveredTimeline } from "./Covered";
import { CORE_ITEM_TYPES, CoreItem } from "./items";
import { registerTimelineKeys } from "./keys";
import { TimelineView } from "./TimelineView";

export const timelineModule: UiModule = {
  id: "core.timeline",
  activate(ui) {
    ui.block({
      id: "timeline",
      title: "Timeline",
      scope: "thread",
      placement: { slot: "thread.tabs", order: 0 },
      icon: MessagesSquareIcon,
      whenCovered: CoveredTimeline,
      render: (context) =>
        context.timeline ? (
          <>
            <TimelineView thread={context.thread} timeline={context.timeline} />
            <Composer thread={context.thread} timeline={context.timeline} provider={context.provider} context={context} />
          </>
        ) : (
          <div className="empty">Loading…</div>
        ),
    });
    registerTimelineKeys(ui);
    for (const type of CORE_ITEM_TYPES) ui.itemRenderer(type, CoreItem);
  },
};
