import { EyeIcon, MessageCircleQuestionIcon, ScanSearchIcon } from "lucide-react";

import type { Thread } from "../../api/protocol.gen";
import { reviewLine, reviewStage } from "../../state/startedReviews";
import { useApp } from "../../state/store";
import { useSidebarMode } from "../../ui/sidebarMode";
import { Badge } from "@/components/ui/badge";

/** Where the review stands and, listed among the threads, that it is a review. */
export function ReviewBadge({ thread }: { thread: Thread }) {
  const threads = useApp((state) => state.threads);
  const size = useApp((state) => state.reviewSizes[thread.id]);
  const mixed = useSidebarMode() === "all";
  const stage = reviewStage(thread, threads, size);
  return (
    <>
      {stage && (
        <span
          className="inline-flex items-center gap-0.5 text-xs text-muted-foreground tabular-nums"
          title={reviewLine(thread, threads, size)}
        >
          {stage.kind === "asks" && <MessageCircleQuestionIcon aria-label="Asks you" className="size-3" />}
          {stage.kind === "looking" && (
            <>
              <ScanSearchIcon aria-label="Pre-review" className="size-3" />…
            </>
          )}
          {stage.kind === "viewed" && (
            <>
              <EyeIcon className="size-3" />
              {stage.files === null ? stage.viewed : `${stage.viewed}/${stage.files}`}
            </>
          )}
          {stage.kind === "findings" && (
            <>
              <ScanSearchIcon className="size-3" />
              {stage.count}
            </>
          )}
        </span>
      )}
      {mixed && <Badge variant="outline">review</Badge>}
    </>
  );
}
