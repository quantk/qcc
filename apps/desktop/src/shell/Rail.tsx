import { ArrowLeftIcon, PlusIcon, SearchIcon } from "lucide-react";

import { useApp } from "../state/store";
import { useUi } from "../ui/registry";
import { leaveReviews } from "../ui/sidebarMode";
import { SidebarToggle } from "./SidebarToggle";
import { useScreens } from "./useScreens";
import { ViewButton } from "./ViewButton";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";

/** The collapsed sidebar: what of it can be an icon. Its width is `RAIL_WIDTH`. */
export function Rail() {
  const newThread = useUi((snapshot) => snapshot.commands.find((command) => command.id === "thread.new"));
  const find = useUi((snapshot) => snapshot.commands.find((command) => command.id === "thread.find"));
  const railItems = useUi((snapshot) => snapshot.rail);
  const footItems = useUi((snapshot) => snapshot.sidebarFoot);
  const connected = useApp((state) => state.daemon.status === "connected");
  const { top, bottom, current, mode } = useScreens();

  return (
    <TooltipProvider delay={300}>
      {/* The left pixel puts the toggle where the expanded sidebar's header has it. */}
      <aside className="sidebar items-center gap-1 overflow-x-hidden overflow-y-auto pt-3 pb-1.5 pl-px [scrollbar-width:none]">
        <SidebarToggle expanded={false} />
        {newThread && (
          <Tooltip>
            <TooltipTrigger
              render={<Button size="icon-sm" disabled={!connected} onClick={newThread.run} aria-label={newThread.title} />}
            >
              <PlusIcon />
            </TooltipTrigger>
            <TooltipContent side="right">
              {newThread.title}
              {newThread.shortcut && <Kbd>{newThread.shortcut}</Kbd>}
            </TooltipContent>
          </Tooltip>
        )}
        {find && (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  className="text-muted-foreground hover:bg-card hover:text-foreground"
                  onClick={find.run}
                  aria-label="Find a thread"
                />
              }
            >
              <SearchIcon />
            </TooltipTrigger>
            <TooltipContent side="right">
              Find a thread
              {find.shortcut && <Kbd>{find.shortcut}</Kbd>}
            </TooltipContent>
          </Tooltip>
        )}
        {railItems.map((item) => (
          <item.render key={item.id} />
        ))}
        {top.length > 0 && (
          <nav className="flex flex-col items-center gap-1" aria-label="Screens">
            {top.map((view) => (
              <ViewButton key={view.id} view={view} current={view.id === current} side="right" />
            ))}
          </nav>
        )}
        {/* Last, so no icon moves when it comes. */}
        {mode === "reviews" && (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  className="text-muted-foreground hover:bg-card hover:text-foreground"
                  onClick={leaveReviews}
                  aria-label="Back to the threads"
                />
              }
            >
              <ArrowLeftIcon />
            </TooltipTrigger>
            <TooltipContent side="right">Back to the threads</TooltipContent>
          </Tooltip>
        )}
        <span className="flex-1" />
        {footItems.map((item) => item.rail && <item.rail key={item.id} />)}
        {bottom.length > 0 && (
          <nav className="flex flex-col items-center gap-1" aria-label="Setup">
            {bottom.map((view) => (
              <ViewButton key={view.id} view={view} current={view.id === current} side="right" />
            ))}
          </nav>
        )}
      </aside>
    </TooltipProvider>
  );
}
