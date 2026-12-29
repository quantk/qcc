// Changes of others that wait for the user's review, and the screen a review is read on.

import { GitPullRequestArrowIcon } from "lucide-react";
import { useMemo } from "react";

import { badgeLabel, entriesOf, myMove } from "../../state/reviews";
import { REVIEWS_VIEW, reviewsMark } from "../../state/startedReviews";
import { useApp } from "../../state/store";
import type { UiModule, ViewBadge } from "../../ui/registry";
import { leaveReviews, sidebarModeNow, useSidebarMode } from "../../ui/sidebarMode";
import { STEP_KEYS } from "../changes/stepKeys";
import { canStep, stepFinding } from "./FindingsBar";
import { ReviewBadge } from "./ReviewBadge";
import { ReviewScreen } from "./ReviewScreen";
import { ReviewsView } from "./ReviewsView";
import { useReviews, watchReviews } from "./reader";

function useReviewsBadge(): ViewBadge | null {
  const { result } = useReviews().lists.involvingMe;
  const threads = useApp((state) => state.threads);
  const seen = useApp((state) => state.seen);
  const mode = useSidebarMode();
  return useMemo(() => {
    const move = myMove(entriesOf(result));
    const count = move.waiting + move.changed;
    // Listed with the threads, they show it on their own rows.
    const mark = mode === "all" ? null : reviewsMark(threads, seen);
    return count > 0 || mark ? { count, label: badgeLabel(move), ...(mark && { mark }) } : null;
  }, [result, threads, seen, mode]);
}

export const reviewsModule: UiModule = {
  id: "core.reviews",
  activate(ui) {
    ui.block({
      id: REVIEWS_VIEW,
      title: "Reviews",
      hint: "Changes on your code hosts that wait for your review",
      scope: "app",
      placement: { slot: "views", order: 30 },
      icon: GitPullRequestArrowIcon,
      useBadge: useReviewsBadge,
      render: ReviewsView,
    });
    ui.threadScreen({
      id: "review",
      order: 0,
      when: (thread) => Boolean(thread.review),
      render: ReviewScreen,
    });
    ui.threadBadge({
      id: "review",
      order: 5,
      when: (thread) => Boolean(thread.review),
      render: ReviewBadge,
    });
    ui.command({
      id: "reviews.leave",
      title: "Back from the reviews to the threads",
      enabled: () => sidebarModeNow() === "reviews",
      run: leaveReviews,
    });
    ui.command({ id: "reviews.next-finding", title: "Next finding of the review", keys: STEP_KEYS.next, enabled: canStep, run: () => stepFinding(1) });
    ui.command({ id: "reviews.previous-finding", title: "Previous finding of the review", keys: STEP_KEYS.previous, enabled: canStep, run: () => stepFinding(-1) });
    return watchReviews();
  },
};
