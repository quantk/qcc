import { useMemo } from "react";

import { REVIEWS_VIEW } from "../state/startedReviews";
import { useApp } from "../state/store";
import { useSlot } from "../ui/blocks";
import { useSidebarMode } from "../ui/sidebarMode";
import { isAppBlock } from "../ui/views";

/** The screens the sidebar has buttons for, and which of them is shown. */
export function useScreens() {
  const topSlot = useSlot("views");
  const footSlot = useSlot("views.foot");
  const top = useMemo(() => topSlot.filter(isAppBlock), [topSlot]);
  const bottom = useMemo(() => footSlot.filter(isAppBlock), [footSlot]);
  const viewId = useApp((state) => state.view) ?? (top[0] ?? bottom[0])?.id;
  const mode = useSidebarMode();
  // A view is current only while no thread covers it; Reviews is over its threads too.
  const covered = useApp((state) => state.selected) !== null;
  const current = mode === "reviews" ? REVIEWS_VIEW : covered ? undefined : viewId;
  return { top, bottom, current, mode };
}
