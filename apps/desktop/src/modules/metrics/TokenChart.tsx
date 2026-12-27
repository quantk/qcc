import { type PointerEvent, useState } from "react";

import { type Day, axisLabel, tokensOf, valueScale } from "../../state/metrics";
import { compactNumber, exactNumber } from "../../util/format";
import { Legend, type Series } from "./parts";
import { SectionHeading } from "../../ui/kit/SectionHeading";
import { cn } from "@/lib/utils";

export const dayLabel = (day: number, long = false) =>
  new Date(day).toLocaleDateString(undefined, long ? { weekday: "short", month: "short", day: "numeric" } : { month: "short", day: "numeric" });

/**
 * Stacked bars of the tokens spent each day, on a value axis with grid lines. Hovering a day,
 * or tapping it on a touch screen, spells it out above the bars; otherwise the last day is.
 */
export function TokenChart({ days, series, period }: { days: readonly Day[]; series: readonly Series[]; period: string }) {
  const [picked, setPicked] = useState<number | null>(null);
  const { top, ticks } = valueScale(Math.max(0, ...days.map((day) => tokensOf(day.totals))), 3);
  const focus = picked ?? days.length - 1;
  const day = days[focus];
  const dense = days.length > 45;
  const leave = (event: PointerEvent) => {
    if (event.pointerType === "mouse") setPicked(null);
  };
  const middle = days.length >= 5 ? Math.floor((days.length - 1) / 2) : null;
  return (
    <section className="flex flex-col gap-item" aria-label="Tokens per day">
      <div className="flex items-baseline justify-between gap-item">
        <SectionHeading as="h2">Tokens per day</SectionHeading>
        <span className="text-meta text-muted-foreground tabular-nums">{period}</span>
      </div>
      {day && (
        <div className="flex min-h-5 flex-wrap gap-x-4 text-meta text-muted-foreground tabular-nums">
          <span className="text-foreground">
            {dayLabel(day.day, true)} · {exactNumber(tokensOf(day.totals))} tokens
          </span>
          {series
            .filter((entry) => day.groups.has(entry.key))
            .map((entry) => (
              <span key={entry.key} className="flex items-center gap-1.5">
                <span className={`size-2 rounded-xs ${entry.fill}`} />
                {entry.label} {compactNumber(tokensOf(day.groups.get(entry.key)!))}
              </span>
            ))}
        </div>
      )}
      <div className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2">
        <div className="relative h-40 min-w-7 text-right text-meta text-faint tabular-nums" aria-hidden>
          {ticks.map((tick) => (
            <span
              key={tick}
              className="absolute right-0 block translate-y-1/2 leading-none"
              style={{ bottom: `${(tick / top) * 100}%` }}
            >
              {axisLabel(tick)}
            </span>
          ))}
          {/* Holds the column as wide as its longest label; the labels themselves are absolute. */}
          <span className="invisible block h-0 overflow-hidden">{axisLabel(top)}</span>
        </div>
        <div
          className="relative h-40"
          role="img"
          aria-label={`Tokens per day over ${days.length} days, up to ${axisLabel(top)}; the list below has them by group`}
          onPointerLeave={leave}
        >
          {ticks.map((tick) => (
            <span
              key={tick}
              aria-hidden
              className={cn("absolute inset-x-0 border-t", tick === 0 ? "border-border" : "border-dashed border-border/70")}
              style={{ bottom: `${(tick / top) * 100}%` }}
            />
          ))}
          <div className={cn("relative flex h-full items-end", dense ? "gap-px" : "gap-[2px]")}>
            {days.map((entry, index) => (
              <div
                key={entry.day}
                className="flex h-full min-w-0 flex-1 flex-col items-center justify-end"
                onPointerEnter={() => setPicked(index)}
                onPointerDown={() => setPicked(index)}
              >
                {/* Bottom-up in slot order; a 2px gap of surface keeps segments apart. */}
                <div
                  className={cn("flex w-full max-w-6 flex-col-reverse gap-[2px]", index !== focus && "opacity-75")}
                  style={{ height: `${(tokensOf(entry.totals) / top) * 100}%` }}
                >
                  {series
                    .filter((item) => entry.groups.has(item.key))
                    .map((item, position, shown) => (
                      <div
                        key={item.key}
                        className={cn("min-h-[2px] w-full", item.fill, position === shown.length - 1 && "rounded-t-xs")}
                        style={{ flexGrow: tokensOf(entry.groups.get(item.key)!), flexBasis: 0 }}
                      />
                    ))}
                </div>
              </div>
            ))}
          </div>
        </div>
        <span />
        <div className="relative mt-1 h-4 text-meta text-muted-foreground tabular-nums" aria-hidden>
          {days[0] && <span className="absolute left-0">{dayLabel(days[0].day)}</span>}
          {middle !== null && (
            <span
              className="absolute -translate-x-1/2 whitespace-nowrap"
              style={{ left: `${((middle + 0.5) / days.length) * 100}%` }}
            >
              {dayLabel(days[middle]!.day)}
            </span>
          )}
          {days.length > 1 && <span className="absolute right-0">{dayLabel(days.at(-1)!.day)}</span>}
        </div>
      </div>
      {series.length > 1 && <Legend series={series} />}
    </section>
  );
}
