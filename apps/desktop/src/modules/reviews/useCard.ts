import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { cardAction } from "../../state/cardKeys";
import type { SkipMark } from "../../state/findingTalks";

/** A card in the diff that can have the focus, and takes its keys then. */
export function useCard(props: {
  id: string;
  /** It was just gone to. */
  here: boolean;
  /** The card to take the focus when it is gone to. */
  focusing?: RefObject<string | null>;
  mark: SkipMark;
  skip: (skipped: boolean) => void;
  ask: () => void;
}) {
  const { id, here, focusing, mark, skip, ask } = props;
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!here || focusing?.current !== id) return;
    focusing.current = null;
    card.current?.focus({ preventScroll: true });
  }, [here, focusing, id]);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const action = cardAction(event.nativeEvent);
    if (action === null || (action === "skip" && mark.blocked)) return;
    if (action === "ask") ask();
    else skip(!mark.skipped);
    event.preventDefault();
    event.stopPropagation();
  };
  return { card, onKeyDown };
}
