import { LayoutGridIcon } from "lucide-react";
import { type ReactElement, type ReactNode, type Ref, useMemo } from "react";

import type { ThreadId } from "../api/protocol.gen";
import { type SlotId, SLOTS, arrange, blocksIn, fits, isPinned, moveBlock, placementOf, resetBlock } from "../state/blocks";
import { blockTab } from "../state/openTabs";
import { store, useApp } from "../state/store";
import { type Block, type ThreadContext, blockApplies, ui, useUi } from "./registry";
import { Button } from "@/components/ui/button";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Popover, PopoverContent, PopoverHeader, PopoverTitle, PopoverTrigger } from "@/components/ui/popover";

/** A thread's slot still has to ask each `blockApplies`. */
export function useSlot(slot: SlotId): Block[] {
  const blocks = useUi((snapshot) => snapshot.blocks);
  const layout = useApp((state) => state.blockLayout);
  return useMemo(() => blocksIn(blocks, layout, slot), [blocks, layout, slot]);
}

export function useArrangement() {
  const blocks = useUi((snapshot) => snapshot.blocks);
  const layout = useApp((state) => state.blockLayout);
  return useMemo(() => arrange(blocks, layout), [blocks, layout]);
}

/** `slot: null` hides the block. `pinned`: at the left end of the side panel. */
export function placeBlock(id: string, slot: SlotId | null, index?: number, pinned = false): void {
  const { blockLayout } = store().getState();
  store().setBlockLayout(moveBlock(ui.getSnapshot().blocks, blockLayout, id, slot, index, pinned));
}

/** Back to where it stands by default, if that is in the panel's menu; else to the end of the menu. */
function unpinBlock({ id, placement }: Block): void {
  if (placement.slot === "thread.panel" && !isPinned(placement)) store().setBlockLayout(resetBlock(store().getState().blockLayout, id));
  else placeBlock(id, "thread.panel");
}

export function BlockContent({ block, context }: { block: Block; context?: ThreadContext }) {
  if (block.scope === "app") return <block.render />;
  return context ? <block.render {...context} /> : null;
}

const ARRANGE_COMMAND = "layout.edit";

/** Where a block may go from where it is, in its right-click menu. */
export function BlockMenuItems({ block }: { block: Block }) {
  const layout = useApp((state) => state.blockLayout);
  const arrangeCommand = useUi((snapshot) => snapshot.commands.find((command) => command.id === ARRANGE_COMMAND));
  const current = placementOf(block, layout);
  const pinned = isPinned(current);
  const targets = SLOTS.filter((slot) => slot.id !== current.slot && fits(block.scope, slot.id));
  return (
    <>
      {current.slot === "thread.panel" && (
        <ContextMenuItem onClick={() => (pinned ? unpinBlock(block) : placeBlock(block.id, "thread.panel", undefined, true))}>
          {pinned ? "Unpin" : "Pin in the side panel"}
        </ContextMenuItem>
      )}
      {targets.map((slot) => (
        <ContextMenuItem key={slot.id} onClick={() => placeBlock(block.id, slot.id)}>
          Move to {slot.title.toLowerCase()}
        </ContextMenuItem>
      ))}
      <ContextMenuItem onClick={() => placeBlock(block.id, null)}>Hide</ContextMenuItem>
      {arrangeCommand && (
        <>
          <ContextMenuSeparator />
          <ContextMenuItem onClick={arrangeCommand.run}>{arrangeCommand.title}…</ContextMenuItem>
        </>
      )}
    </>
  );
}

/** A block's right-click menu around `render`, the element that names it (a tab). */
export function BlockMenu(props: { block: Block; render: ReactElement; children: ReactNode }) {
  return (
    <ContextMenu>
      <ContextMenuTrigger render={props.render}>{props.children}</ContextMenuTrigger>
      <ContextMenuContent className="min-w-52">
        <BlockMenuItems block={props.block} />
      </ContextMenuContent>
    </ContextMenu>
  );
}

/** Null while the block is hidden or unknown. */
export function useBlockSlot(id: string): SlotId | null {
  const block = useUi((snapshot) => snapshot.blocks.find((candidate) => candidate.id === id));
  const layout = useApp((state) => state.blockLayout);
  return block ? placementOf(block, layout).slot : null;
}

function openAsTab(block: Block, threadId: ThreadId): void {
  const menu = block.scope === "thread" ? block.menu : undefined;
  if (menu?.open) menu.open(threadId);
  else store().openTab(threadId, menu?.tab?.(threadId) ?? blockTab(block.id));
}

/**
 * Says whether it could: a block that is hidden or stands beside the composer is not opened
 * behind the user's back.
 */
export function showThreadBlock(id: string, threadId: ThreadId | null = store().getState().selected): boolean {
  const block = ui.getSnapshot().blocks.find((candidate) => candidate.id === id);
  if (!block || threadId === null) return false;
  const place = placementOf(block, store().getState().blockLayout);
  if (place.slot === "thread.tabs") store().showCentre(threadId, id);
  else if (isPinned(place)) store().showTab(threadId, id);
  else if (place.slot === "thread.panel") openAsTab(block, threadId);
  else return false;
  return true;
}

/** For what the user has asked for by name: a block without a place of its own opens as a tab. */
export function openThreadBlock(id: string, threadId: ThreadId): void {
  if (showThreadBlock(id, threadId)) return;
  const block = ui.getSnapshot().blocks.find((candidate) => candidate.id === id);
  if (block) openAsTab(block, threadId);
}

/** Each block draws its own frame; one with nothing to show for the thread takes no room. */
export function BlockStack({ slot, context }: { slot: SlotId; context: ThreadContext }) {
  const blocks = useSlot(slot).filter((block) => blockApplies(block, context));
  if (blocks.length === 0) return null;
  return (
    <div className="flex flex-col gap-1.5">
      {blocks.map((block) => (
        <BlockMenu key={block.id} block={block} render={<div className="min-w-0 empty:hidden" />}>
          <BlockContent block={block} context={context} />
        </BlockMenu>
      ))}
    </div>
  );
}

/**
 * Each chip shows its block's `summary` (or icon and title) and opens its content in a
 * popover. A block with nothing to show for the thread takes no room. `className` replaces the
 * layout of the row.
 */
export function BlockChips(props: {
  slot: SlotId;
  context: ThreadContext;
  className?: string;
  ref?: Ref<HTMLSpanElement>;
}) {
  const { slot, context } = props;
  const blocks = useSlot(slot).filter((block) => blockApplies(block, context));
  if (blocks.length === 0) return null;
  return (
    <span ref={props.ref} data-slot="block-chips" className={props.className ?? "flex flex-wrap items-center gap-1.5"}>
      {blocks.map((block) => (
        <BlockChip key={block.id} block={block} context={context} />
      ))}
    </span>
  );
}

function BlockChip({ block, context }: { block: Block; context: ThreadContext }) {
  if (block.scope === "thread" && block.chip) {
    return (
      <BlockMenu block={block} render={<span className="contents" />}>
        <block.chip {...context} />
      </BlockMenu>
    );
  }
  const Icon = block.icon ?? LayoutGridIcon;
  const face = !block.summary ? (
    <>
      <Icon /> {block.title}
    </>
  ) : block.scope === "app" ? (
    <block.summary />
  ) : (
    <block.summary {...context} />
  );
  return (
    <Popover>
      <BlockMenu block={block} render={<span className="contents" />}>
        <PopoverTrigger
          render={
            <Button
              type="button"
              variant="outline"
              size="xs"
              title={block.hint ?? block.title}
              className="bg-card text-muted-foreground has-data-attention:border-(--blue) has-data-attention:bg-(--blue)/10 has-data-attention:text-foreground"
            />
          }
        >
          {face}
        </PopoverTrigger>
      </BlockMenu>
      <PopoverContent side="top" align="start" className="max-h-[min(480px,60vh)] w-96 max-w-[calc(100vw-2rem)] gap-2 overflow-y-auto">
        <PopoverHeader>
          <PopoverTitle>{block.title}</PopoverTitle>
        </PopoverHeader>
        <div className="flex min-h-0 flex-col">
          <BlockContent block={block} context={context} />
        </div>
      </PopoverContent>
    </Popover>
  );
}
