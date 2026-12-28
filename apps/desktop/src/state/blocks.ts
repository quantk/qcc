// The user's layout stores only changes over each block's default place, so a block
// that arrives later (a plugin's, on the next connection) takes its own default place,
// and a block that is gone for now keeps its place for when it comes back.

import type { BlockScope, DesktopSlot } from "../api/protocol.gen";

export type Scope = BlockScope;

/** The daemon checks places against the same slots (`qcc desktop layout`). */
export type SlotId = DesktopSlot;

export type SlotInfo = {
  id: SlotId;
  title: string;
  hint: string;
  /** A thread slot provides the app's context too. */
  provides: Scope;
};

/** In the order the settings list them. */
export const SLOTS: readonly SlotInfo[] = [
  { id: "views", title: "Screens", hint: "Buttons at the top of the sidebar, each a screen of its own", provides: "app" },
  { id: "views.foot", title: "Setup screens", hint: "Buttons at the foot of the sidebar, out of the threads' way", provides: "app" },
  { id: "sidebar", title: "Sidebar", hint: "Sections at the bottom of the sidebar, always in view", provides: "app" },
  { id: "thread.tabs", title: "Over the conversation", hint: "Tabs in the middle, in place of the conversation", provides: "thread" },
  {
    id: "thread.panel",
    title: "Thread side panel",
    hint: "Opened from the panel's “+” menu as tabs, or pinned at its left end",
    provides: "thread",
  },
  {
    id: "thread.dock",
    title: "Above the composer",
    hint: "Panels pinned over the message box, in view while the timeline scrolls",
    provides: "thread",
  },
  {
    id: "thread.composer",
    title: "Beside the composer",
    hint: "Chips in the bar under the message box, each opening its block in a popover",
    provides: "thread",
  },
];

export function slotInfo(slot: SlotId): SlotInfo {
  return SLOTS.find((info) => info.id === slot) as SlotInfo;
}

/**
 * A null slot means hidden. In the side panel a block with a negative order is pinned at the left
 * end; the others are offered in the "+" menu. No earlier version wrote one, so whoever placed a
 * block there before finds it in the menu.
 */
export type Placement = { slot: SlotId | null; order: number };

export type BlockInfo = { id: string; scope: Scope; placement: Placement };

export type Layout = Readonly<Record<string, Placement>>;

export const defaultLayout: Layout = {};

export function fits(scope: Scope, slot: SlotId): boolean {
  return scope === "app" || slotInfo(slot).provides === "thread";
}

/** A stored place that no longer fits the block is ignored. */
export function placementOf(block: BlockInfo, layout: Layout): Placement {
  const chosen = layout[block.id];
  if (chosen && (chosen.slot === null || fits(block.scope, chosen.slot))) return chosen;
  return block.placement;
}

export type Arrangement<B> = { slots: Record<SlotId, B[]>; hidden: B[] };

const byOrder = (a: { order: number; id: string }, b: { order: number; id: string }) =>
  a.order - b.order || a.id.localeCompare(b.id);

export function arrange<B extends BlockInfo>(blocks: readonly B[], layout: Layout): Arrangement<B> {
  const placed = blocks.map((block) => ({ block, id: block.id, ...placementOf(block, layout) }));
  placed.sort(byOrder);
  const slots = Object.fromEntries(SLOTS.map((slot) => [slot.id, [] as B[]])) as Record<SlotId, B[]>;
  const hidden: B[] = [];
  for (const { block, slot } of placed) (slot ? slots[slot] : hidden).push(block);
  hidden.sort((a, b) => a.id.localeCompare(b.id));
  return { slots, hidden };
}

export function blocksIn<B extends BlockInfo>(blocks: readonly B[], layout: Layout, slot: SlotId): B[] {
  return arrange(blocks, layout).slots[slot];
}

export function isPinned({ slot, order }: Placement): boolean {
  return slot === "thread.panel" && order < 0;
}

/** It is in view without a tab of the side panel. */
export function standsByItself(place: Placement): boolean {
  return isPinned(place) || place.slot === "thread.tabs" || place.slot === "thread.dock";
}

/** Gaps between orders, so a block arriving later can stand between. */
const STEP = 10;

/**
 * `index` counts among the slot's blocks without the moved one, in the side panel among the
 * pinned or the others. Every one of them gets its order written down, so the order the user sees
 * is the order that stays.
 */
export function moveBlock(
  blocks: readonly BlockInfo[],
  layout: Layout,
  id: string,
  slot: SlotId | null,
  index = Number.POSITIVE_INFINITY,
  pinned = false,
): Layout {
  const block = blocks.find((candidate) => candidate.id === id);
  if (!block || (slot !== null && !fits(block.scope, slot))) return layout;
  const next: Record<string, Placement> = { ...layout };
  if (slot === null) {
    next[id] = { slot: null, order: 0 };
    return prune(blocks, next);
  }
  const pins = pinned && slot === "thread.panel";
  const others = blocksIn(blocks, layout, slot).filter(
    (other) => other.id !== id && isPinned(placementOf(other, layout)) === pins,
  );
  const at = Math.max(0, Math.min(index, others.length));
  const ordered = [...others.slice(0, at), block, ...others.slice(at)];
  const first = pins ? -ordered.length : 0;
  ordered.forEach((member, position) => {
    next[member.id] = { slot, order: (first + position) * STEP };
  });
  return prune(blocks, next);
}

export function resetBlock(layout: Layout, id: string): Layout {
  if (!(id in layout)) return layout;
  const next = { ...layout };
  delete next[id];
  return next;
}

/** Unknown blocks are kept: they may come back. */
function prune(blocks: readonly BlockInfo[], layout: Record<string, Placement>): Layout {
  for (const block of blocks) {
    const chosen = layout[block.id];
    if (chosen && chosen.slot === block.placement.slot && chosen.order === block.placement.order) {
      delete layout[block.id];
    }
  }
  return layout;
}

const SLOT_IDS = new Set<string>(SLOTS.map((slot) => slot.id));

/**
 * Built-in blocks gone for good, mapped to their successors. Unlike a plugin's block
 * they never come back, so a stored layout drops them and what pointed at one (the
 * side panel's tab) opens its successor.
 */
export const RETIRED_BLOCKS: Readonly<Record<string, string>> = {
  "changes.panel": "changes",
};

/** Built-in blocks gone for good with nothing in their place; a stored layout drops them too. */
const REMOVED_BLOCKS: ReadonlySet<string> = new Set(["overview", "live"]);

export function currentBlockId(id: string): string {
  return Object.hasOwn(RETIRED_BLOCKS, id) ? RETIRED_BLOCKS[id]! : id;
}

/** Anything malformed is left out rather than trusted. */
export function parseLayout(value: unknown): Layout {
  if (!value || typeof value !== "object" || Array.isArray(value)) return defaultLayout;
  const layout: Record<string, Placement> = {};
  for (const [id, entry] of Object.entries(value as Record<string, unknown>)) {
    if (!entry || typeof entry !== "object" || Object.hasOwn(RETIRED_BLOCKS, id) || REMOVED_BLOCKS.has(id)) continue;
    const { slot, order } = entry as Record<string, unknown>;
    if (typeof order !== "number" || !Number.isFinite(order)) continue;
    if (slot === null || (typeof slot === "string" && SLOT_IDS.has(slot))) {
      layout[id] = { slot: slot as SlotId | null, order };
    }
  }
  return layout;
}

/** `middles` are of the slot's blocks without the dragged one, top to bottom. */
export function dropIndex(middles: readonly number[], y: number): number {
  const index = middles.findIndex((middle) => y < middle);
  return index === -1 ? middles.length : index;
}
