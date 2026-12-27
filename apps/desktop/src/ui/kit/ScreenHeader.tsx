import type { ReactNode } from "react";

import { cn } from "@/lib/utils";

/**
 * A screen's content column: 720px of content inside the screen's padding. Screens that are
 * tables and charts (Metrics, Memory) take the whole width instead.
 */
export const screenColumn = "w-full max-w-3xl px-6 narrow:px-gutter";

/**
 * The head of a screen: its title, what can be done there (`size="sm"` buttons) and, under
 * the title, an optional line saying what the screen is, which makes the head taller.
 */
export function ScreenHeader({
  title,
  description,
  actions,
  className,
}: {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  className?: string;
}) {
  return (
    <header
      className={cn("flex min-h-header flex-none flex-wrap items-center gap-x-3 gap-y-2 border-b px-6 py-2 narrow:px-gutter", className)}
    >
      <div className="min-w-0 flex-1">
        <h1 className="text-lg font-semibold">{title}</h1>
        {description && <p className="text-sm text-muted-foreground">{description}</p>}
      </div>
      {actions}
    </header>
  );
}
