// The parts the side panel's tabs are made of, so Context, Activity and Info read as one.

import { type ReactNode, createContext, useContext } from "react";

import { cn } from "@/lib/utils";
import { SectionHeading } from "../../ui/kit/SectionHeading";

/** In the summary sections follow one another without lines, under quiet headings. */
export const QuietSections = createContext(false);

export function Section({
  title,
  aside,
  children,
  className,
}: {
  title: ReactNode;
  aside?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  const quiet = useContext(QuietSections);
  return (
    <section
      className={cn(
        "flex flex-col px-4 narrow:px-gutter",
        quiet ? "gap-2.5 py-3 first:pt-4 last:pb-5" : "gap-group border-b py-4 last:border-b-0",
        className,
      )}
    >
      <div className="flex min-h-6 items-center justify-between gap-item">
        <SectionHeading className="min-w-0 truncate">{title}</SectionHeading>
        {aside && <span className="flex flex-none items-center gap-1 text-meta text-muted-foreground tabular-nums">{aside}</span>}
      </div>
      {children}
    </section>
  );
}

export function Fact({ label, children, title }: { label: string; children: ReactNode; title?: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3 text-sm" title={title}>
      <span className="min-w-0 truncate text-muted-foreground">{label}</span>
      <span className="min-w-0 truncate text-right tabular-nums">{children}</span>
    </div>
  );
}

export function Quiet({ children }: { children: ReactNode }) {
  return <p className="text-sm text-muted-foreground">{children}</p>;
}

/** A number that stands out, with what it is under it. */
export function Stat({ label, children, className }: { label: ReactNode; children: ReactNode; className?: string }) {
  return (
    <div className={cn("flex min-w-0 flex-col gap-0.5 rounded-card border bg-card px-3 py-2.5", className)}>
      <span className="line-clamp-2 text-meta leading-tight text-muted-foreground">{label}</span>
      <span className="truncate text-xl leading-tight font-semibold tabular-nums">{children}</span>
    </div>
  );
}
