import { ChevronRightIcon, NetworkIcon } from "lucide-react";
import { useMemo } from "react";

import type { Thread } from "../../api/protocol.gen";
import { tallyChildren, tallyLabel, tallyParts } from "../../state/lineage";
import { attentionOf, cardTime, childStatus, threadTitle } from "../../state/selectors";
import { childStateTone, threadTone, threadToneLabel } from "../../state/status";
import { store, useApp } from "../../state/store";
import { StatusDot } from "../../ui/kit";
import { showThreadBlock, useBlockSlot } from "../../ui/blocks";
import { useNow } from "../../util/useNow";
import { Button } from "@/components/ui/button";
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "@/components/ui/item";
import { cn } from "@/lib/utils";
import { AGENTS } from "./LineageViews";

export function ChildrenChip({ children }: { children: readonly Thread[] }) {
  const tally = useMemo(() => tallyChildren(children), [children]);
  return (
    <span className="flex items-center gap-2 tabular-nums" title={tallyLabel(tally)} aria-label={tallyLabel(tally)}>
      <span className="flex items-center gap-1 text-foreground">
        <NetworkIcon />
        {tally.total}
      </span>
      {tallyParts(tally).map((part) => (
        <span
          key={part.key}
          className={cn(
            "flex items-center gap-1",
            // Where the composer bar is narrow the total stays, and what waits for the user
            // until the tint of the chip alone has to say it.
            part.key === "waiting"
              ? "font-medium text-(--blue) @max-[400px]/composer:hidden"
              : "@max-[520px]/composer:hidden",
          )}
          data-attention={part.key === "waiting" ? "" : undefined}
        >
          <StatusDot tone={childStateTone[part.key]} />
          {part.count}
        </span>
      ))}
    </span>
  );
}

/** The ones that want the user come first. */
export function ChildrenGlance({ children }: { children: readonly Thread[] }) {
  const seen = useApp((state) => state.seen);
  const now = useNow(1000);
  const tally = useMemo(() => tallyChildren(children), [children]);
  const agentsSlot = useBlockSlot(AGENTS);
  const canOpenAgents = agentsSlot === "thread.tabs" || agentsSlot === "thread.panel";
  const ordered = useMemo(
    () => [...children].sort((a, b) => urgency[attentionOf(a)] - urgency[attentionOf(b)]),
    [children],
  );
  return (
    <div className="flex flex-col gap-1">
      <p className="px-1 text-xs text-muted-foreground">{tallyLabel(tally)}</p>
      <ul className="flex flex-col">
        {ordered.map((child) => {
          const attention = attentionOf(child);
          return (
            <li key={child.id}>
              <Item
                size="xs"
                className="flex-nowrap px-1.5 py-1.5 hover:bg-muted"
                render={<button type="button" onClick={() => store().select(child.id)} title={`Open ${threadTitle(child)}`} />}
              >
                <ItemMedia>
                  <StatusDot tone={threadTone(child, seen)} title={threadToneLabel(child, seen)} />
                </ItemMedia>
                <ItemContent className="min-w-0">
                  <ItemTitle className="w-full font-normal">
                    <span className="truncate">{threadTitle(child)}</span>
                  </ItemTitle>
                  <ItemDescription
                    className={cn(
                      "line-clamp-1",
                      attention === "waiting" && "text-(--blue)",
                      attention === "failed" && "text-destructive",
                    )}
                  >
                    {childStatus(child)}
                  </ItemDescription>
                </ItemContent>
                <ItemActions className="text-xs text-muted-foreground tabular-nums">
                  {cardTime(child, now)}
                  <ChevronRightIcon className="size-3.5" />
                </ItemActions>
              </Item>
            </li>
          );
        })}
      </ul>
      {canOpenAgents && (
        <Button variant="ghost" size="xs" className="self-start text-muted-foreground" onClick={() => showThreadBlock(AGENTS)}>
          Answer and follow them in Agents
        </Button>
      )}
    </div>
  );
}

const urgency = { waiting: 0, failed: 1, active: 2, idle: 3, archived: 4 } as const;
