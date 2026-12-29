import type { Thread } from "../api/protocol.gen";
import type { StatusTone } from "../state/status";
import { StatusDot } from "./kit/StatusMark";
import { type ViewBadge, useUi } from "./registry";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

export function ThreadBadges({ thread, className }: { thread: Thread; className?: string }) {
  const badges = useUi((snapshot) => snapshot.badges).filter((badge) => badge.when?.(thread) ?? true);
  if (badges.length === 0) return null;
  return (
    // Some know only as they draw whether they have anything to say.
    <span className={cn(className ?? "inline-flex shrink-0 items-center gap-1.5", "empty:hidden")}>
      {badges.map((badge) => (
        <badge.render key={badge.id} thread={thread} />
      ))}
    </span>
  );
}

/** The number in the corner of an icon button (which is `relative`) on the sidebar's color. */
export function CountBadge({ count, attention }: { count: number; attention: boolean }) {
  return (
    <Badge
      aria-hidden
      className={cn(
        "pointer-events-none absolute -top-1 -right-1 h-4 min-w-4 px-1 text-count tabular-nums ring-2 ring-secondary",
        attention && "bg-(--blue) text-background",
      )}
    >
      {count > 99 ? "99+" : count}
    </Badge>
  );
}

/** The status in the lower corner of the same button, apart from the number in the upper one. */
export function CornerMark({ tone }: { tone: StatusTone }) {
  return <StatusDot tone={tone} className="pointer-events-none absolute right-0.5 bottom-0.5 size-2.5 border-0 ring-2 ring-secondary" />;
}

export const badgeLines = (badge: ViewBadge | null): string[] =>
  badge ? [badge.label, badge.mark?.label ?? ""].filter((line) => line !== "") : [];
