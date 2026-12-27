// The line at the top of a thread's side panel: what is pinned, the open tabs, "+" and Expand.

import { Maximize2Icon, Minimize2Icon, XIcon } from "lucide-react";
import { type DragEvent, type MouseEvent, type ReactNode, useState } from "react";

import type { ThreadId } from "../api/protocol.gen";
import { store } from "../state/store";
import { BlockMenu, BlockMenuItems } from "../ui/blocks";
import type { Panel, PanelTab } from "../ui/panel";
import type { Block, ThreadContext, ViewBadge } from "../ui/registry";
import { PanelMenu } from "./PanelMenu";
import { Said } from "./Said";
import { TabStrip } from "./TabStrip";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { TabsTrigger } from "@/components/ui/tabs";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** A tab is quiet until the mouse is over it; the one shown is a raised box. */
const TAB = cn(
  "relative h-8 flex-none rounded-control border-transparent text-sm font-normal text-muted-foreground transition-colors duration-(--motion-fast) after:hidden narrow:h-11",
  // `!`: the line variant of the tabs keeps its triggers transparent with a stronger selector.
  "hover:bg-card! hover:text-foreground dark:text-muted-foreground dark:hover:text-foreground",
  "data-active:border-border! data-active:bg-card! data-active:text-foreground dark:data-active:text-foreground",
);

export function PanelStrip(props: {
  context: ThreadContext;
  panel: Panel;
  expanded: boolean;
  /** Null where hiding it is up to the button in the thread's header. */
  hide: (() => void) | null;
}) {
  const { context, panel, expanded, hide } = props;
  const { pinned, tabs, tab, pin } = panel;
  const threadId = context.thread.id;
  const active = tab?.tab.id ?? pin?.id ?? null;
  const show = (id: string) => store().showTab(threadId, id);
  const { dragged, over, handlers } = useReordering(threadId);
  // The header's buttons sit 12px from the top of the strip, and the header stretches the strip to
  // its height: the row goes on their line, not in the middle of the strip.
  return (
    <div className="flex flex-none items-start border-b bg-muted px-2 pt-2.5 narrow:pt-1">
      <div className="flex h-8 min-w-0 flex-1 items-center gap-1 narrow:h-11">
        <TabStrip active={active} count={tabs.length} show={show} className="min-w-0" list="h-8 max-w-full gap-1 p-0 narrow:h-11" label="Side panel">
          {pinned.length > 0 && (
            // In view however far the tabs are scrolled. Its right padding is the gap before the first tab,
            // so a tab sliding under it is hidden up to there; the negative margin gives the gap back.
            <span data-strip-pinned className="sticky left-0 z-10 -mr-1 flex h-full flex-none items-center gap-1 bg-muted pr-1">
              {pinned.map((block) => (
                <Badged key={block.id} useBadge={block.useBadge}>
                  {(badge) => <PinnedTab block={block} badge={badge} threadId={threadId} />}
                </Badged>
              ))}
              {tabs.length > 0 && <span className="h-5 w-px flex-none bg-border" role="separator" aria-orientation="vertical" />}
            </span>
          )}
          {tabs.map((shown) => (
            <Badged key={shown.tab.id} useBadge={shown.useBadge}>
              {(badge) => (
                <Said say={shown.useTitle} otherwise={shown.title}>
                  {(title) => (
                    <Said say={shown.useHint} otherwise={shown.hint}>
                      {(hint) => (
                        <OpenTab
                          shown={shown}
                          title={title}
                          hint={hint}
                          badge={badge}
                          threadId={threadId}
                          active={shown === tab}
                          dragged={dragged === shown.tab.id}
                          marked={over === shown.tab.id}
                          handlers={handlers(shown.tab.id)}
                        />
                      )}
                    </Said>
                  )}
                </Said>
              )}
            </Badged>
          ))}
          {/* Room to drop a tab after the last one. */}
          {dragged && <span className={cn("h-6 w-6 flex-none border-l-2 border-transparent", over === END && "border-primary")} {...handlers(null)} />}
        </TabStrip>
        <PanelMenu context={context} panel={panel} />
        <span className="flex-1" />
        <Button
          variant="ghost"
          size="icon-sm"
          title={expanded ? "Back beside the chat" : "Expand over the chat"}
          aria-pressed={expanded}
          className={cn("flex-none", expanded && "bg-primary/20 text-primary hover:bg-primary/25 hover:text-primary dark:hover:bg-primary/25")}
          onClick={() => store().expandPanel(threadId, !expanded)}
        >
          {expanded ? <Minimize2Icon /> : <Maximize2Icon />}
        </Button>
        {hide && (
          <Button variant="ghost" size="icon-sm" className="flex-none" title="Hide the side panel (Ctrl+B)" onClick={hide}>
            <XIcon />
          </Button>
        )}
      </div>
    </div>
  );
}

const END = "";

/** Dragging a tab along the line; it goes before the one it is dropped on. */
function useReordering(threadId: ThreadId) {
  const [dragged, setDragged] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const stop = () => {
    setDragged(null);
    setOver(null);
  };
  const handlers = (id: string | null) => ({
    draggable: id !== null,
    onDragStart: (event: DragEvent) => {
      event.dataTransfer.effectAllowed = "move";
      setDragged(id);
    },
    onDragEnd: stop,
    onDragOver: (event: DragEvent) => {
      if (dragged === null) return;
      event.preventDefault();
      setOver(id === dragged ? null : (id ?? END));
    },
    onDrop: (event: DragEvent) => {
      if (dragged === null) return;
      event.preventDefault();
      store().moveTab(threadId, dragged, id);
      stop();
    },
  });
  return { dragged, over, handlers };
}

/** Calls the hook in a component of its own, as a hook may not be called conditionally. */
function Badged({ useBadge, children }: { useBadge?: () => ViewBadge | null; children: (badge: ViewBadge | null) => ReactNode }) {
  return useBadge ? <WithBadge useBadge={useBadge}>{children}</WithBadge> : children(null);
}

function WithBadge({ useBadge, children }: { useBadge: () => ViewBadge | null; children: (badge: ViewBadge | null) => ReactNode }) {
  return children(useBadge());
}

function Mark({ badge, apart }: { badge: ViewBadge | null; apart: boolean }) {
  if (!badge) return null;
  const tone = badge.tone === "attention" ? "bg-(--blue) text-background" : "";
  if (badge.count > 0) {
    return (
      <Badge
        aria-hidden
        className={cn("pointer-events-none h-4 min-w-4 px-1 text-count tabular-nums", apart && "absolute -top-0.5 -right-1 ring-2 ring-muted", tone)}
      >
        {badge.count > 99 ? "99+" : badge.count}
      </Badge>
    );
  }
  if (!badge.dot) return null;
  const look = badge.dot === "hollow" ? "border border-muted-foreground" : "bg-primary";
  return <span aria-hidden className={cn("pointer-events-none size-2 flex-none rounded-full", look, apart && "absolute top-1 right-1")} />;
}

/** With an icon it shows only that, its title in the tooltip. */
function PinnedTab({ block, badge, threadId }: { block: Block; badge: ViewBadge | null; threadId: ThreadId }) {
  const Icon = block.icon;
  const name = badge ? `${block.title}: ${badge.label}` : block.title;
  // Pressed again it goes back to the panel's first page.
  const again = (event: MouseEvent<HTMLElement>) => {
    if (event.currentTarget.hasAttribute("data-active")) store().showTab(threadId, null);
  };
  const trigger = (
    <TabsTrigger value={block.id} data-tab-id={block.id} aria-label={name} className={cn(TAB, Icon ? "w-8 px-0 narrow:w-11" : "px-2")} onClick={again} />
  );
  if (!Icon) {
    return (
      <BlockMenu block={block} render={trigger}>
        {block.title}
        <Mark badge={badge} apart={false} />
      </BlockMenu>
    );
  }
  return (
    <BlockMenu block={block} render={<span className="contents" />}>
      <Tooltip>
        <TooltipTrigger render={trigger}>
          <Icon />
          <Mark badge={badge} apart />
        </TooltipTrigger>
        <TooltipContent side="bottom" className="flex-col items-start gap-0.5">
          <span>{block.title}</span>
          {badge && <span className="opacity-70">{badge.label}</span>}
        </TooltipContent>
      </Tooltip>
    </BlockMenu>
  );
}

function OpenTab(props: {
  shown: PanelTab;
  title: string;
  hint: string;
  badge: ViewBadge | null;
  threadId: ThreadId;
  active: boolean;
  dragged: boolean;
  /** A tab dragged over it would go before it. */
  marked: boolean;
  handlers: object;
}) {
  const { shown, title, hint, badge, threadId, active, dragged, marked, handlers } = props;
  const { tab, icon: Icon } = shown;
  const close = () => store().closeTabs(threadId, [tab.id]);
  const onMiddle = (event: MouseEvent) => {
    if (event.button !== 1) return;
    event.preventDefault();
    close();
  };
  return (
    <ContextMenu>
      <ContextMenuTrigger
        render={
          <TabsTrigger
            value={tab.id}
            data-tab-id={tab.id}
            title={badge ? `${hint}\n${badge.label}` : hint}
            className={cn(
              TAB,
              "max-w-56 gap-1.5 px-2",
              active && "pr-1",
              dragged && "opacity-50",
              marked && "before:absolute before:inset-y-1 before:-left-1 before:w-0.5 before:rounded-full before:bg-primary",
            )}
            // The middle button would start autoscroll; it closes instead, on release.
            onMouseDown={(event: MouseEvent) => event.button === 1 && event.preventDefault()}
            onMouseUp={onMiddle}
            {...handlers}
          />
        }
      >
        {"kind" in shown && shown.kind.mark ? (
          <shown.kind.mark params={tab.params} threadId={threadId} className="size-4! flex-none" />
        ) : (
          Icon && <Icon className="size-4! flex-none" />
        )}
        <span className="min-w-0 truncate">{title}</span>
        <Mark badge={badge} apart={false} />
        {active && (
          // Not a button: the trigger is one already. It takes the click before the tab does.
          <span
            role="button"
            tabIndex={-1}
            aria-label="Close the tab"
            title="Close (Ctrl+W)"
            className="inline-flex size-5 flex-none items-center justify-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground"
            onPointerDown={(event) => event.stopPropagation()}
            onClick={(event) => {
              event.stopPropagation();
              close();
            }}
          >
            <XIcon className="size-3.5!" />
          </span>
        )}
      </ContextMenuTrigger>
      <ContextMenuContent className="min-w-52">
        <ContextMenuItem onClick={close}>Close</ContextMenuItem>
        <ContextMenuItem onClick={() => store().closeOtherTabs(threadId, tab.id)}>Close others</ContextMenuItem>
        <ContextMenuItem onClick={() => store().closeAllTabs(threadId)}>Close all</ContextMenuItem>
        {"block" in shown && (
          <>
            <ContextMenuSeparator />
            <BlockMenuItems block={shown.block} />
          </>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}
