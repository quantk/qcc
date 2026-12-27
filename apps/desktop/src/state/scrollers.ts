// What scrolls by itself and not by the browser, as a terminal does, for the Vim mode's keys.

export type Scroller = {
  element: HTMLElement;
  /** In pixels, down when positive, and no further than there is. */
  scrollBy(pixels: number): void;
};

const drawn = new Set<Scroller>();

/** Says that it is on the screen; returns how to say that it is not any more. */
export function scrollsItself(scroller: Scroller): () => void {
  drawn.add(scroller);
  return () => void drawn.delete(scroller);
}

export const scrollerIn = (root: Pick<Node, "contains">): Scroller | null => [...drawn].findLast(({ element }) => root.contains(element)) ?? null;
