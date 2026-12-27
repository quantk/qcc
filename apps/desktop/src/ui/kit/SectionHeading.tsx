import { InfoIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";

/** The look of a section's label, for one that has to be something else, such as a fold's trigger. */
export const sectionLabel = "text-meta font-medium tracking-wide text-muted-foreground uppercase";

/** The label over a section of a screen or a panel. */
export function SectionHeading({
  as: Heading = "h3",
  count,
  info,
  hint,
  actions,
  className,
  children,
}: {
  as?: "h2" | "h3" | "h4";
  count?: ReactNode;
  /** Said on request, behind an (i) after the label. */
  info?: { label: string; content: ReactNode };
  /** Said beside the label. */
  hint?: ReactNode;
  /** Across from the label. */
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  const more = count !== undefined || info !== undefined;
  const framed = hint !== undefined || actions !== undefined;
  const heading = (
    <Heading className={cn(sectionLabel, more && "flex items-center gap-1.5", !framed && className)}>
      {children}
      {count !== undefined && <span className="font-normal text-faint tabular-nums">{count}</span>}
      {info && (
        <Popover>
          <PopoverTrigger render={<Button variant="ghost" size="icon-xs" className="text-faint" aria-label={info.label} />}>
            <InfoIcon />
          </PopoverTrigger>
          <PopoverContent align="start" className="w-72 text-sm font-normal tracking-normal normal-case">
            {info.content}
          </PopoverContent>
        </Popover>
      )}
    </Heading>
  );
  if (!framed) return heading;
  return (
    <div className={cn("flex flex-wrap items-center justify-between gap-2", className)}>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-2">
        {heading}
        {hint !== undefined && <span className="text-compact text-muted-foreground">{hint}</span>}
      </div>
      {actions !== undefined && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}
