import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

import { cardAction } from "../../state/cardKeys";
import type { CommentMark } from "../../state/reviewComments";
import type { Closing } from "../../state/reviewThreads";

/** A card that can have the focus, and takes its keys then. */
export function useCard(props: {
  id: string;
  /** It was just gone to. */
  here: boolean;
  /** The card to take the focus when it is gone to. */
  focusing?: RefObject<string | null>;
  closing: Closing | null;
  close: (closed: boolean) => void;
  comment: () => void;
  commentMark: CommentMark;
  ask: () => void;
  /** None while an agent is at it. */
  check?: () => void;
}) {
  const { id, here, focusing, closing, close, comment, commentMark, ask, check } = props;
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!here || focusing?.current !== id) return;
    focusing.current = null;
    card.current?.focus({ preventScroll: true });
  }, [here, focusing, id]);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const action = cardAction(event.nativeEvent);
    switch (action) {
      case null:
        return;
      case "ask":
        ask();
        break;
      case "comment":
        if (commentMark.blocked) return;
        comment();
        break;
      case "check":
        if (!check) return;
        check();
        break;
      default:
        // The two keys differ as the words do: one closes it for everybody.
        if (closing?.how !== action || closing.blocked) return;
        close(!closing.closed);
    }
    event.preventDefault();
    event.stopPropagation();
  };
  return { card, onKeyDown };
}
