import type { Virtualizer } from "@tanstack/react-virtual";

/**
 * A chart, a diagram or a page grows its row once it is drawn, after the row was first measured.
 * The virtualizer makes up for that above the view except while the reader scrolls up, as the
 * write of the scroll position would disturb them; here it is held meanwhile (`deferScrollWrites`),
 * and without it all in view jumps by what the row grew.
 */
export function keepViewOnResize<T extends Element>(virtualizer: Virtualizer<T, Element>) {
  virtualizer.shouldAdjustScrollPositionOnItemSizeChange = (item, _delta, { itemSizeCache, scrollOffset }) => {
    const top = scrollOffset ?? 0;
    // A guess was wrong for the whole row; a row across the edge of the view changes below the edge.
    return itemSizeCache.has(item.key) ? item.end <= top : item.start < top;
  };
}
