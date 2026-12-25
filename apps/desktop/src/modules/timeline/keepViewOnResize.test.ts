import { Virtualizer } from "@tanstack/react-virtual";
import { expect, it } from "vitest";

import { keepViewOnResize } from "./keepViewOnResize";

/** Rows of 50 px, scrolled up to 200: rows 0 to 3 are above the view, row 4 is the first in it. */
function scrolledUp(top = 200) {
  const element = { scrollTop: 300, scrollHeight: 1000, clientHeight: 100 } as unknown as HTMLElement;
  let scroll = (_offset: number, _scrolling: boolean) => {};
  const written: number[] = [];
  const virtualizer = new Virtualizer<HTMLElement, Element>({
    count: 20,
    getScrollElement: () => element,
    estimateSize: () => 40,
    scrollToFn: (offset, { adjustments = 0 }) => written.push(offset + adjustments),
    observeElementRect: (_, report) => report({ width: 100, height: 100 }),
    observeElementOffset: (_, report) => {
      scroll = report;
      report(300, false);
    },
  });
  virtualizer._willUpdate();
  virtualizer.getVirtualItems();
  for (let index = 0; index < 20; index++) virtualizer.resizeItem(index, 50);
  keepViewOnResize(virtualizer);
  scroll(top, true);
  expect(virtualizer.scrollDirection).toBe("backward");
  written.length = 0;
  return { virtualizer, written };
}

it("makes up for a row above the view that grows while scrolling up", () => {
  const { virtualizer, written } = scrolledUp();
  virtualizer.resizeItem(2, 150);
  expect(written).toEqual([300]);
});

it("leaves the view alone when a row in it, or across its edge, grows", () => {
  const { virtualizer, written } = scrolledUp(220);
  virtualizer.resizeItem(4, 150);
  virtualizer.resizeItem(5, 150);
  expect(written).toEqual([]);
});
