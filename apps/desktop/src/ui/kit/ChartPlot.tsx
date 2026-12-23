import { type KeyboardEvent, type PointerEvent, useEffect, useId, useMemo, useRef, useState } from "react";

import { type Chart, axisTitle, exactValue, withUnit } from "../../state/chart";
import { type Point, chartLayout, nearestIndex, segments, valueExtent } from "../../state/chartLayout";
import { cn } from "@/lib/utils";

/*
 * A series is told apart by more than its color: a marker's shape and a line's dashes, a
 * bar's hatching. Index by the series' place in the source.
 */
const color = (series: number) => `var(--series-${series + 1})`;
const DASHES = [undefined, "7 4", "2 3", "9 3 2 3", "14 4", "5 2 1 2 1 2"];

function Marker({ series, x, y }: { series: number; x: number; y: number }) {
  const paint = { fill: color(series), stroke: "var(--card)", strokeWidth: 1.5 };
  switch (series) {
    case 1:
      return <rect x={x - 4} y={y - 4} width={8} height={8} {...paint} />;
    case 2:
      return <path d={`M${x} ${y - 5.5}L${x + 5} ${y + 3.5}H${x - 5}Z`} {...paint} />;
    case 3:
      return <path d={`M${x} ${y - 5.5}L${x + 5.5} ${y}L${x} ${y + 5.5}L${x - 5.5} ${y}Z`} {...paint} />;
    case 4:
      return <path d={`M${x} ${y + 5.5}L${x + 5} ${y - 3.5}H${x - 5}Z`} {...paint} />;
    case 5:
      return (
        <path
          d={`M${x - 2} ${y - 5}h4v3h3v4h-3v3h-4v-3h-3v-4h3Z`}
          {...paint}
          strokeWidth={1}
        />
      );
    default:
      return <circle cx={x} cy={y} r={4.5} {...paint} />;
  }
}

const HATCHES = [null, "M-1 7L7 -1M-1 1L1 -1M5 7L7 5", "M2 2h2v2h-2Z", "M-1 -1L7 7M5 -1L7 1M-1 5L1 7", "M0 3H6", "M0 3H6M3 0V6"];

function Hatches({ id, count }: { id: string; count: number }) {
  return (
    <defs>
      {HATCHES.slice(0, count).map(
        (d, series) =>
          d && (
            <pattern key={series} id={`${id}-${series}`} width={6} height={6} patternUnits="userSpaceOnUse">
              <path d={d} fill="none" stroke="var(--card)" strokeWidth={1.4} strokeOpacity={0.75} />
            </pattern>
          ),
      )}
    </defs>
  );
}

/** A series' sign in the legend and the tooltip, drawn as it is in the plot. */
function Swatch({ chart, series, id }: { chart: Chart; series: number; id: string }) {
  return (
    <svg aria-hidden width={18} height={10} className="flex-none overflow-visible">
      {chart.type === "bar" ? (
        <>
          <rect x={4} width={10} height={10} rx={2} fill={color(series)} />
          {series > 0 && <rect x={4} width={10} height={10} rx={2} fill={`url(#${id}-${series})`} />}
        </>
      ) : (
        <>
          {chart.type !== "scatter" && (
            <path d="M0 5H18" stroke={color(series)} strokeWidth={2} strokeDasharray={DASHES[series]} />
          )}
          <Marker series={series} x={9} y={5} />
        </>
      )}
    </svg>
  );
}

const line = (points: readonly Point[]) => points.map((point, i) => `${i ? "L" : "M"}${point.x} ${point.y}`).join("");

/** The box's width and the size of its text, which follows the timeline's text size. */
function useBox() {
  const box = useRef<HTMLDivElement>(null);
  const probe = useRef<HTMLSpanElement>(null);
  const [size, setSize] = useState({ width: 0, font: 12 });
  useEffect(() => {
    const observer = new ResizeObserver(() => {
      if (!box.current || !probe.current) return;
      const width = box.current.clientWidth;
      const font = parseFloat(getComputedStyle(probe.current).fontSize) || 12;
      setSize((old) => (old.width === width && old.font === font ? old : { width, font }));
    });
    observer.observe(box.current!);
    observer.observe(probe.current!);
    return () => observer.disconnect();
  }, []);
  return { box, probe, ...size };
}

const xText = (chart: Chart, index: number) => withUnit(chart.x.texts[index]!, chart.x.unit);
const valueText = (chart: Chart, value: number | null) =>
  value === null ? exactValue(null) : withUnit(exactValue(value), chart.y.unit);
const seriesName = (chart: Chart, series: number) => chart.series[series]!.name || chart.y.label || "Value";

function summary(chart: Chart): string {
  const [low, high] = valueExtent({ ...chart, stacked: false, type: "line" });
  const count = chart.x.texts.length;
  return [
    `${chart.stacked ? "Stacked " : ""}${chart.type} chart${chart.title ? `: ${chart.title}` : ""}.`,
    chart.series.length > 1 ? `Series: ${chart.series.map((entry) => entry.name).join(", ")}.` : "",
    `${count} ${count === 1 ? "value" : "values"} of x from ${xText(chart, 0)} to ${xText(chart, count - 1)}.`,
    `Values from ${valueText(chart, low)} to ${valueText(chart, high)}.`,
    "Arrow keys read them one by one.",
  ]
    .filter(Boolean)
    .join(" ");
}

export function ChartPlot({ chart }: { chart: Chart }) {
  const id = `chart-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const { box, probe, width: boxWidth, font } = useBox();
  const [picked, setPicked] = useState<number | null>(null);
  // Bars too thin to see help nobody: a crowded chart scrolls instead.
  const columns = chart.type === "bar" && !chart.stacked ? chart.series.length : 1;
  const needed = chart.type === "bar" ? chart.x.texts.length * (columns * 3 + 3) + 60 : 0;
  const width = Math.max(boxWidth, needed);
  const layout = useMemo(() => (boxWidth ? chartLayout(chart, width, font) : null), [chart, width, boxWidth, font]);
  const index = picked !== null && picked < chart.x.texts.length ? picked : null;

  const point = (event: PointerEvent<SVGSVGElement>) => {
    if (!layout) return;
    const rect = event.currentTarget.getBoundingClientRect();
    setPicked(nearestIndex(layout, event.clientX - rect.left, event.clientY - rect.top, chart.type === "scatter"));
  };
  const key = (event: KeyboardEvent) => {
    if (!layout) return;
    const { order } = layout;
    const at = index === null ? -1 : order.indexOf(index);
    let next: number;
    if (event.key === "ArrowRight") next = Math.min(order.length - 1, at + 1);
    else if (event.key === "ArrowLeft") next = at < 0 ? order.length - 1 : Math.max(0, at - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = order.length - 1;
    else if (event.key === "Escape" && index !== null) {
      event.stopPropagation();
      setPicked(null);
      return;
    } else return;
    event.preventDefault();
    setPicked(order[next]!);
  };

  const xTitle = axisTitle(chart.x.label, chart.x.unit) + (chart.x.zoned ? " (UTC)" : "");
  const yTitle = axisTitle(chart.y.label, chart.y.unit);
  // Markers that touch hide the line and its dashes.
  const marked = !!layout && layout.plot.width / chart.x.texts.length >= 14;

  return (
    <div className="flex flex-col gap-1 p-3 text-xs">
      <span ref={probe} aria-hidden className="pointer-events-none absolute invisible w-[10em] text-xs">
        &nbsp;
      </span>
      {chart.title && <div className="text-sm font-medium">{chart.title}</div>}
      {chart.series.length > 1 && (
        <ul className="m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0">
          {chart.series.map((entry, series) => (
            <li key={entry.name} className="flex min-w-0 items-center gap-1.5">
              <Swatch chart={chart} series={series} id={id} />
              <span className="min-w-0">{entry.name}</span>
            </li>
          ))}
        </ul>
      )}
      {yTitle && <div className="text-muted-foreground">{yTitle}</div>}
      <div
        ref={box}
        className="relative min-h-32 overflow-x-auto overflow-y-hidden rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
        tabIndex={0}
        role="group"
        aria-label={summary(chart)}
        onKeyDown={key}
        onBlur={() => setPicked(null)}
      >
        {layout && (
          <div className="relative" style={{ width: layout.width }}>
            <svg
              aria-hidden
              width={layout.width}
              height={layout.height}
              className="block touch-pan-y"
              onPointerMove={point}
              onPointerDown={point}
              onPointerLeave={(event) => event.pointerType === "mouse" && setPicked(null)}
            >
              <Hatches id={id} count={chart.series.length} />
              {layout.yTicks.map((tick) => (
                <g key={tick.y}>
                  <path
                    d={`M${layout.plot.left} ${tick.y}h${layout.plot.width}`}
                    stroke="var(--border)"
                    strokeDasharray={tick.zero ? undefined : "3 3"}
                  />
                  <text x={layout.plot.left - 8} y={tick.y} textAnchor="end" dominantBaseline="middle" className="fill-faint tabular-nums">
                    {tick.label}
                  </text>
                </g>
              ))}
              {layout.xTicks.map((tick) => {
                const y = layout.plot.top + layout.plot.height + font * (tick.rotated ? 1 : 1.3);
                return (
                  <text
                    key={tick.x}
                    x={tick.x}
                    y={y}
                    textAnchor={tick.anchor}
                    transform={tick.rotated ? `rotate(-40 ${tick.x} ${y})` : undefined}
                    className="fill-muted-foreground tabular-nums"
                  >
                    {tick.label}
                  </text>
                );
              })}
              {index !== null && chart.type !== "bar" && (
                <path d={`M${layout.xs[index]} ${layout.plot.top}v${layout.plot.height}`} stroke="var(--text-faint)" />
              )}
              {layout.bars.map((bar) => {
                const r = Math.min(3, bar.width / 2, bar.height);
                const { x, y, width: w, height: h } = bar;
                const d = bar.up
                  ? `M${x} ${y + h}V${y + r}q0 ${-r} ${r} ${-r}h${w - 2 * r}q${r} 0 ${r} ${r}V${y + h}Z`
                  : `M${x} ${y}V${y + h - r}q0 ${r} ${r} ${r}h${w - 2 * r}q${r} 0 ${r} ${-r}V${y}Z`;
                return (
                  <g key={`${bar.series}-${bar.index}`} opacity={index === null || index === bar.index ? 1 : 0.55}>
                    <path d={d} fill={color(bar.series)} />
                    {bar.series > 0 && <path d={d} fill={`url(#${id}-${bar.series})`} />}
                  </g>
                );
              })}
              {layout.points.map((points, series) => {
                const runs = segments(points, layout.order);
                return (
                  <g key={series}>
                    {chart.type === "area" &&
                      runs.map((run, i) => (
                        <path
                          key={i}
                          d={`${line(run)}L${run.at(-1)!.x} ${layout.zeroY}L${run[0]!.x} ${layout.zeroY}Z`}
                          fill={color(series)}
                          fillOpacity={0.16}
                        />
                      ))}
                    {chart.type !== "scatter" &&
                      runs.map((run, i) => (
                        <path
                          key={i}
                          d={line(run)}
                          fill="none"
                          stroke={color(series)}
                          strokeWidth={2}
                          strokeDasharray={DASHES[series]}
                          strokeLinejoin="round"
                        />
                      ))}
                    {runs.flatMap((run) =>
                      // A point alone between gaps has no line to show it.
                      chart.type === "scatter" || marked || run.length === 1
                        ? run.map((at) => <Marker key={`${at.x}-${at.y}`} series={series} x={at.x} y={at.y} />)
                        : [],
                    )}
                    {index !== null && points[index] && <Marker series={series} x={points[index].x} y={points[index].y} />}
                  </g>
                );
              })}
            </svg>
            {index !== null && (
              <Tooltip chart={chart} index={index} id={id} x={layout.xs[index]!} width={layout.width} top={layout.plot.top} />
            )}
          </div>
        )}
      </div>
      {xTitle && <div className="text-center text-muted-foreground">{xTitle}</div>}
      <span className="sr-only" aria-live="polite">
        {index !== null &&
          `${xText(chart, index)}: ${chart.series
            .map((entry, series) => `${seriesName(chart, series)} ${valueText(chart, entry.values[index]!)}`)
            .join(", ")}`}
      </span>
    </div>
  );
}

function Tooltip(props: { chart: Chart; index: number; id: string; x: number; width: number; top: number }) {
  const { chart, index, x, width } = props;
  const rightward = x < width / 2;
  const total = chart.stacked && chart.series.length > 1;
  return (
    <div
      aria-hidden
      className={cn("pointer-events-none absolute z-10 rounded-control border bg-popover px-2 py-1.5 shadow-md")}
      style={{
        top: props.top,
        maxWidth: (rightward ? width - x : x) - 12,
        ...(rightward ? { left: x + 10 } : { right: width - x + 10 }),
      }}
    >
      <div className="text-muted-foreground tabular-nums">{xText(chart, index)}</div>
      {chart.series.map((entry, series) => (
        <div key={entry.name} className="flex items-center gap-1.5">
          <Swatch chart={chart} series={series} id={props.id} />
          <span className="min-w-0 flex-1 truncate">{seriesName(chart, series)}</span>
          <span className="pl-2 font-medium tabular-nums">{valueText(chart, entry.values[index]!)}</span>
        </div>
      ))}
      {total && (
        <div className="mt-0.5 flex justify-between gap-2 border-t pt-0.5">
          <span>Total</span>
          <span className="font-medium tabular-nums">
            {valueText(chart, chart.series.reduce((sum, entry) => sum + (entry.values[index] ?? 0), 0))}
          </span>
        </div>
      )}
    </div>
  );
}

export function ChartTable({ chart }: { chart: Chart }) {
  return (
    <div className="max-h-96 overflow-auto p-3">
      <table className="m-0" aria-label={chart.title || "Chart data"}>
        <thead>
          <tr>
            <th className="text-left">{axisTitle(chart.x.label, chart.x.unit) || "x"}</th>
            {chart.series.map((entry, series) => (
              <th key={entry.name} className="text-right">
                {axisTitle(seriesName(chart, series), chart.y.unit)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="tabular-nums">
          {chart.x.texts.map((label, index) => (
            <tr key={index}>
              <td>{label}</td>
              {chart.series.map((entry) => (
                <td key={entry.name} className="text-right">
                  {exactValue(entry.values[index]!)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
