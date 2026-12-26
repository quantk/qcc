// The thread's own tabs (blocks of `thread.tabs`, placed by the layout, never closed)
// come first, then the tabs the user opened, which close with the cross, middle button or Ctrl+W.

import { XIcon } from "lucide-react";
import { type MouseEvent, useEffect, useRef } from "react";

import type { ThreadId } from "../api/protocol.gen";
import type { OpenTab } from "../state/openTabs";
import { store } from "../state/store";
import { BlockMenu } from "../ui/blocks";
import type { Block, TabKind } from "../ui/registry";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";

export type ShownTab = { tab: OpenTab; kind: TabKind };

export function ThreadTabBar(props: {
  threadId: ThreadId;
  blocks: readonly Block[];
  open: readonly ShownTab[];
  /** A block's id or an open tab's. */
  active: string;
}) {
  const { threadId, blocks, open, active } = props;
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = list.current?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(active)}"]`);
    element?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active, open.length]);

  return (
    <Tabs value={active} onValueChange={(value) => store().showTab(threadId, String(value))} className="border-b px-4">
      {/* Scrolls sideways instead of wrapping; no scrollbar, which would cross the tabs' underline. */}
      <TabsList
        ref={list}
        variant="line"
        className="h-10 w-full justify-start! overflow-x-auto overflow-y-hidden [scrollbar-width:none]"
        onWheel={(event) => {
          if (event.deltaY !== 0 && event.currentTarget.scrollWidth > event.currentTarget.clientWidth) {
            event.currentTarget.scrollLeft += event.deltaY;
          }
        }}
      >
        {blocks.map((block) => (
          <BlockMenu
            key={block.id}
            block={block}
            render={<TabsTrigger value={block.id} data-tab-id={block.id} className="flex-none px-2.5 after:bg-primary" />}
          >
            {block.title}
          </BlockMenu>
        ))}
        {open.length > 0 && <span className="mx-1 h-5 w-px flex-none bg-border" role="separator" aria-orientation="vertical" />}
        {open.map(({ tab, kind }) => (
          <OpenTabTrigger key={tab.id} threadId={threadId} tab={tab} kind={kind} />
        ))}
      </TabsList>
    </Tabs>
  );
}

function OpenTabTrigger({ threadId, tab, kind }: { threadId: ThreadId; tab: OpenTab; kind: TabKind }) {
  const Icon = kind.icon;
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
            title={kind.hint?.(tab.params) ?? kind.title(tab.params)}
            className="group/tab max-w-56 flex-none gap-1 pr-1 pl-2 after:bg-primary"
            // The middle button would start autoscroll; it closes instead, on release.
            onMouseDown={(event: MouseEvent) => event.button === 1 && event.preventDefault()}
            onMouseUp={onMiddle}
          />
        }
      >
        {Icon && <Icon className="size-3.5! text-muted-foreground" />}
        <span className="min-w-0 truncate">{kind.title(tab.params)}</span>
        {/* Not a button: the trigger is one already. It takes the click before the tab does. */}
        <span
          role="button"
          tabIndex={-1}
          aria-label="Close the tab"
          title="Close (Ctrl+W)"
          className="ml-0.5 inline-flex size-4 flex-none items-center justify-center rounded-sm opacity-60 hover:bg-muted hover:opacity-100 group-data-active/tab:opacity-100"
          onPointerDown={(event) => event.stopPropagation()}
          onClick={(event) => {
            event.stopPropagation();
            close();
          }}
        >
          <XIcon className="size-3!" />
        </span>
      </ContextMenuTrigger>
      <ContextMenuContent className="min-w-44">
        <ContextMenuItem onClick={close}>Close</ContextMenuItem>
        <ContextMenuItem onClick={() => store().closeOtherTabs(threadId, tab.id)}>Close others</ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onClick={() => store().closeAllTabs(threadId)}>Close all</ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
