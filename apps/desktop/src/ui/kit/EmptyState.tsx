import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { cn } from "@/lib/utils";

/** A screen or a list with nothing in it yet. */
export function EmptyState({
  icon: Icon,
  title,
  className,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <Empty className={cn("flex-none border", className)}>
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <Icon />
        </EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        {children && <EmptyDescription>{children}</EmptyDescription>}
      </EmptyHeader>
    </Empty>
  );
}

/** Nothing, said quietly: a small list, a part of a card, a search without results. */
export function EmptyLine({ className, children }: { className?: string; children: ReactNode }) {
  return <p className={cn("text-compact text-muted-foreground", className)}>{children}</p>;
}
