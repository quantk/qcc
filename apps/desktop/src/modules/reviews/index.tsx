// Changes of others that wait for the user's review, and the screen a review is read on.

import { GitPullRequestArrowIcon } from "lucide-react";
import { useMemo } from "react";

import { badgeLabel, entriesOf, myMove } from "../../state/reviews";
import type { UiModule, ViewBadge } from "../../ui/registry";
import { Badge } from "@/components/ui/badge";
import { ReviewScreen, REVIEWS_VIEW } from "./ReviewScreen";
import { ReviewsView } from "./ReviewsView";
import { useReviews, watchReviews } from "./reader";

function useReviewsBadge(): ViewBadge | null {
  const { result } = useReviews().lists.involvingMe;
  return useMemo(() => {
    const move = myMove(entriesOf(result));
    const count = move.waiting + move.changed;
    return count > 0 ? { count, label: badgeLabel(move) } : null;
  }, [result]);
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
      render: () => <Badge variant="outline">review</Badge>,
    });
    return watchReviews();
  },
};
