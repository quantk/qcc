import { AppWindowIcon } from "lucide-react";

import { store } from "../state/store";
import { CornerMark, CountBadge, badgeLines } from "../ui/badges";
import { BlockMenu } from "../ui/blocks";
import { type AppBlock, type ViewBadge, useUi } from "../ui/registry";
import { openViewCommand } from "../ui/views";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

type Side = "top" | "bottom" | "right";

/** A view that counts something reads its count here, so only its own button redraws when it changes. */
export function ViewButton({ view, current, side }: { view: AppBlock; current: boolean; side: Side }) {
  return view.useBadge ? (
    <CountedViewButton view={view} useBadge={view.useBadge} current={current} side={side} />
  ) : (
    <ViewButtonBody view={view} badge={null} current={current} side={side} />
  );
}

function CountedViewButton({
  useBadge,
  ...props
}: { view: AppBlock; useBadge: () => ViewBadge | null; current: boolean; side: Side }) {
  return <ViewButtonBody {...props} badge={useBadge()} />;
}

function ViewButtonBody({
  view,
  badge,
  current,
  side,
}: {
  view: AppBlock;
  badge: ViewBadge | null;
  current: boolean;
  side: Side;
}) {
  const shortcut = useUi((snapshot) => snapshot.commands.find((command) => command.id === openViewCommand(view.id))?.shortcut);
  const Icon = view.icon ?? AppWindowIcon;
  const lines = badgeLines(badge);
  return (
    <BlockMenu block={view} render={<span className="contents" />}>
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              variant="ghost"
              size="icon"
              aria-label={lines.length > 0 ? `${view.title}: ${lines.join(". ")}` : view.title}
              aria-current={current ? "page" : undefined}
              className={cn(
                "relative text-muted-foreground hover:bg-card hover:text-foreground",
                current && "border-border bg-card text-foreground shadow-xs",
              )}
              onClick={() => store().openView(view.id)}
            />
          }
        >
          <Icon />
          {badge && badge.count > 0 && <CountBadge count={badge.count} attention={badge.tone === "attention"} />}
          {badge?.mark && <CornerMark tone={badge.mark.tone} />}
        </TooltipTrigger>
        <TooltipContent side={side} className="flex-col items-start gap-0.5">
          <span className="flex items-center gap-2">
            {view.title}
            {shortcut && <Kbd>{shortcut}</Kbd>}
          </span>
          {lines.map((line) => (
            <span key={line} className="opacity-70">
              {line}
            </span>
          ))}
        </TooltipContent>
      </Tooltip>
    </BlockMenu>
  );
}
