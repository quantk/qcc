import { cn } from "@/lib/utils";

/** In the palette's order; the rest share a neutral gray. */
export const SLOT_FILL = ["bg-chart-1", "bg-chart-2", "bg-chart-3", "bg-chart-4"];
export const OTHER_FILL = "bg-muted-foreground/45";

export const slotFill = (slot: number | undefined) => (slot === undefined ? OTHER_FILL : SLOT_FILL[slot]!);

export type Series = { key: string; label: string; fill: string };

/** The color mark of a series, the same square in the chart's legend, tables and lists. */
export function SeriesMark({ fill, className }: { fill: string; className?: string }) {
  return <span aria-hidden className={cn("size-2.5 flex-none rounded-xs", fill, className)} />;
}

/** A row's part of the whole as a thin bar on a track. */
export function ShareBar({ share, fill, className }: { share: number | null; fill: string; className?: string }) {
  return (
    <span aria-hidden className={cn("block h-1.5 overflow-hidden rounded-full bg-muted", className)}>
      <span className={cn("block h-full rounded-full", fill)} style={{ width: `${Math.max(0, Math.min(1, share ?? 0)) * 100}%` }} />
    </span>
  );
}

export function Legend({ series, className }: { series: readonly Series[]; className?: string }) {
  return (
    <ul className={cn("flex flex-wrap gap-x-4 gap-y-1 text-meta", className)}>
      {series.map((entry) => (
        <li key={entry.key} className="flex min-w-0 items-center gap-1.5">
          <SeriesMark fill={entry.fill} />
          <span className="truncate">{entry.label}</span>
        </li>
      ))}
    </ul>
  );
}
