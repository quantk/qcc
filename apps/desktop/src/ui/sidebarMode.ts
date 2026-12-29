// What the sidebar lists, by what is open and by the user's layout. The rules are in
// `state/startedReviews.ts`.

import { useMemo } from "react";

import { type Layout, arrange } from "../state/blocks";
import { NARROW } from "../state/layout";
import { REVIEWS_VIEW, type SidebarMode, isReviewsPlace, sidebarMode } from "../state/startedReviews";
import { store, useApp } from "../state/store";
import { type Block, ui, useUi } from "./registry";
import { isAppBlock } from "./views";

/** The screens with a button in the sidebar, in the order drawn. */
function screensOf(blocks: readonly Block[], layout: Layout): string[] {
  const { slots } = arrange(blocks, layout);
  return [...slots.views, ...slots["views.foot"]].filter(isAppBlock).map((block) => block.id);
}

const screensNow = () => screensOf(ui.getSnapshot().blocks, store().getState().blockLayout);

export const sidebarModeNow = (): SidebarMode => sidebarMode(store().getState(), screensNow());

export function useSidebarMode(): SidebarMode {
  const blocks = useUi((snapshot) => snapshot.blocks);
  const layout = useApp((state) => state.blockLayout);
  const screens = useMemo(() => screensOf(blocks, layout), [blocks, layout]);
  return useApp((state) => sidebarMode(state, screens));
}

/** Back to the threads: to where the user was before the reviews, or, if nowhere, to another screen. */
export function leaveReviews(): void {
  const screens = screensNow();
  const { threads } = store().getState();
  const found = store().revisit(
    (place) => !isReviewsPlace(place, threads, screens) && !(place.thread !== null && threads[place.thread]?.archived),
  );
  if (!found) store().openView(screens.find((id) => id !== REVIEWS_VIEW) ?? null);
  // A phone has one column, and it is the list that was asked for.
  if (globalThis.matchMedia?.(NARROW).matches) store().showList();
}
