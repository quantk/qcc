/**
 * Where everything in a chart stands, for a given width and text size. Text is measured by
 * an estimate (the labels are short and the margins forgiving), which keeps this pure.
 */

import { niceScale, niceStep } from "./axis";
import type { Chart } from "./chart";

/** The mean width of a character of the app's sans face, as a part of its size. */
const CHAR_WIDTH = 0.62;
/** A longer category is cut on the axis; the tooltip and the table have it whole. */
const MAX_LABEL = 16;
const ROTATION = (40 * Math.PI) / 180;

export type XTick = { x: number; label: string; anchor: "start" | "middle" | "end"; rotated: boolean };
export type Point = { x: number; y: number; value: number };
export type Bar = { series: number; index: number; x: number; y: number; width: number; height: number; up: boolean };

export type Layout = {
  width: number;
  height: number;
  plot: { left: number; top: number; width: number; height: number };
  yTicks: { y: number; label: string; zero: boolean }[];
  xTicks: XTick[];
  /** The pixel x of each x value. */
  xs: number[];
  /** The indices of the x values, left to right. */
  order: number[];
  /** Per series, a point (or a gap) for each x value; empty for bars. */
  points: (Point | null)[][];
  bars: Bar[];
  zeroY: number;
};

/** The value axis: the decimals its step needs, thousands shortened. */
export function tickFormat(ticks: readonly number[], step: number): (value: number) => string {
  const largest = Math.max(...ticks.map(Math.abs));
  const [unit, suffix] =
    largest >= 1e4 && step >= 100 ? (largest >= 1e9 ? [1e9, "B"] : largest >= 1e6 ? [1e6, "M"] : [1e3, "k"]) : [1, ""];
  const part = Number((step / unit).toPrecision(12));
  let decimals = 0;
  while (decimals < 9 && Math.abs(part * 10 ** decimals - Math.round(part * 10 ** decimals)) > 1e-6) decimals += 1;
  return (value) => {
    if (value === 0) return "0";
    if (step < 1e-6) return value.toExponential(1);
    const text = (value / unit).toLocaleString("en-US", {
      minimumFractionDigits: unit === 1 ? decimals : 0,
      maximumFractionDigits: decimals,
    });
    return `${text}${suffix}`;
  };
}

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const FIXED_STEPS = [
  1000, 5000, 15_000, 30_000, 60_000, 5 * 60_000, 15 * 60_000, 30 * 60_000, HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR,
  DAY, 2 * DAY, 7 * DAY, 14 * DAY,
];
const MONTH_STEPS = [1, 2, 3, 6];
/** 5 January 1970, a Monday, so that weeks tick on Mondays. */
const MONDAY = 4 * DAY;

/** About `count` moments on round boundaries of the calendar (UTC) within `low`…`high`. */
export function timeTicks(low: number, high: number, count: number, locale?: string): { time: number; label: string }[] {
  if (high <= low) return [{ time: low, label: dateLabel(low, { month: "short", day: "numeric" }, locale) }];
  const rough = (high - low) / count;
  const fixed = FIXED_STEPS.find((step) => step >= rough);
  if (fixed !== undefined) {
    const from = fixed >= 7 * DAY ? MONDAY : 0;
    const ticks = [];
    for (let time = Math.ceil((low - from) / fixed) * fixed + from; time <= high; time += fixed) {
      const format: Intl.DateTimeFormatOptions =
        fixed >= DAY
          ? { month: "short", day: "numeric" }
          : {
              hour: "2-digit",
              minute: "2-digit",
              hourCycle: "h23",
              ...(fixed < 60_000 && { second: "2-digit" }),
              // Over several days an hour alone does not say which.
              ...(high - low > DAY && { month: "short", day: "numeric" }),
            };
      ticks.push({ time, label: dateLabel(time, format, locale) });
    }
    return ticks;
  }
  const months = MONTH_STEPS.find((step) => step * 30 * DAY >= rough) ?? 12 * Math.max(1, niceStep(rough / (365 * DAY)));
  const step = Math.ceil(months);
  const ticks = [];
  const date = new Date(low);
  for (let month = Math.floor((date.getUTCFullYear() * 12 + date.getUTCMonth()) / step) * step; ; month += step) {
    const time = new Date(0).setUTCFullYear(Math.floor(month / 12), month % 12, 1);
    if (time > high) return ticks;
    if (time < low) continue;
    ticks.push({ time, label: dateLabel(time, step >= 12 ? { year: "numeric" } : { month: "short", year: "numeric" }, locale) });
  }
}

const dateLabel = (time: number, format: Intl.DateTimeFormatOptions, locale?: string) =>
  new Date(time).toLocaleString(locale, { ...format, timeZone: "UTC" });

const cut = (label: string) => (label.length > MAX_LABEL ? `${label.slice(0, MAX_LABEL - 1)}…` : label);

/** The lowest and highest value the axis must hold. */
export function valueExtent(chart: Chart): [number, number] {
  let low = Infinity;
  let high = -Infinity;
  const take = (value: number) => {
    low = Math.min(low, value);
    high = Math.max(high, value);
  };
  if (chart.stacked) {
    chart.x.texts.forEach((_, index) => {
      let up = 0;
      let down = 0;
      for (const { values } of chart.series) {
        const value = values[index] ?? 0;
        if (value > 0) up += value;
        else down += value;
      }
      take(up);
      take(down);
    });
  } else {
    for (const { values } of chart.series) for (const value of values) if (value !== null) take(value);
  }
  // A bar's or an area's size is its distance from zero.
  if (chart.type === "bar" || chart.type === "area") take(0);
  return [low, high];
}

export function chartLayout(chart: Chart, width: number, fontSize: number, locale?: string): Layout {
  const charWidth = fontSize * CHAR_WIDTH;
  const textWidth = (label: string) => label.length * charWidth;
  const plotHeight = Math.round(fontSize * (width < 420 ? 14 : 16));
  const top = Math.ceil(fontSize * 0.75);

  const [low, high] = valueExtent(chart);
  const whole = chart.series.every((entry) => entry.values.every((value) => value === null || Number.isInteger(value)));
  const scale = niceScale(low, high, 4, whole);
  const yLabel = tickFormat(scale.ticks, scale.step);
  const yLabels = scale.ticks.map(yLabel);
  const yGutter = Math.ceil(Math.max(...yLabels.map(textWidth))) + 8;
  const right = Math.ceil(charWidth);

  const count = chart.x.texts.length;
  const order = chart.x.texts.map((_, index) => index).sort((a, b) => chart.x.positions[a]! - chart.x.positions[b]!);
  const category = chart.x.kind === "category";

  // Category labels: across if they fit, slanted if not, and every nth when even those collide.
  let left = yGutter;
  let rotated = false;
  let every = 1;
  const labels = category ? chart.x.texts.map(cut) : [];
  const longest = Math.max(0, ...labels.map(textWidth));
  if (category) {
    const band = Math.max(1, width - left - right) / count;
    if (longest + 6 > band) {
      if (longest <= charWidth * 5) every = Math.ceil((longest + 6) / band);
      else {
        rotated = true;
        // A slanted label reaches left of its column, by its length and by its height.
        const reach = labels.map(
          (label, index) => textWidth(label) * Math.cos(ROTATION) + fontSize * Math.sin(ROTATION) - (index + 0.5) * band,
        );
        left = Math.max(left, Math.ceil(Math.max(...reach)));
        every = Math.ceil((fontSize * 1.6) / (Math.max(1, width - left - right) / count));
      }
    }
  }
  const plotWidth = Math.max(1, width - left - right);
  const band = plotWidth / count;

  let xs: number[];
  let xTicks: XTick[] = [];
  if (category) {
    xs = chart.x.texts.map((_, index) => left + (index + 0.5) * band);
    xTicks = labels.flatMap((label, index) =>
      index % every === 0 ? [{ x: xs[index]!, label, anchor: rotated ? "end" : "middle", rotated } as XTick] : [],
    );
  } else {
    const first = chart.x.positions[order[0]!]!;
    const last = chart.x.positions[order.at(-1)!]!;
    // Room for the markers of the first and the last value.
    const inset = 6;
    const at = (position: number) =>
      last === first ? left + plotWidth / 2 : left + inset + ((position - first) / (last - first)) * (plotWidth - 2 * inset);
    xs = chart.x.positions.map(at);
    const wanted = Math.max(3, Math.min(8, Math.floor(plotWidth / (fontSize * 7))));
    const ticks =
      chart.x.kind === "date"
        ? timeTicks(first, last, wanted, locale).map((tick) => ({ position: tick.time, label: tick.label }))
        : numberTicks(chart.x.positions, first, last, wanted);
    let edge = -Infinity;
    for (const tick of ticks) {
      const x = at(tick.position);
      const size = textWidth(tick.label);
      const anchor = x - size / 2 < 0 ? "start" : x + size / 2 > width ? "end" : "middle";
      const from = anchor === "start" ? x : anchor === "end" ? x - size : x - size / 2;
      if (from < edge + 8) continue;
      edge = from + size;
      xTicks.push({ x, label: tick.label, anchor, rotated: false });
    }
  }

  const bottom = rotated
    ? Math.ceil(longest * Math.sin(ROTATION) + fontSize * 1.5)
    : Math.ceil(fontSize * 1.8);
  const yOf = (value: number) => top + ((scale.max - value) / (scale.max - scale.min)) * plotHeight;
  const zeroY = yOf(Math.min(scale.max, Math.max(scale.min, 0)));

  const points =
    chart.type === "bar"
      ? []
      : chart.series.map((entry) =>
          entry.values.map((value, index) => (value === null ? null : { x: xs[index]!, y: yOf(value), value })),
        );

  const bars: Bar[] = [];
  if (chart.type === "bar") {
    const group = band * (count > 1 ? 0.72 : 0.5);
    const columns = chart.stacked ? 1 : chart.series.length;
    const gap = group / columns > 6 ? 2 : 0;
    const barWidth = Math.max(1, Math.min(fontSize * 3, (group - gap * (columns - 1)) / columns));
    const used = barWidth * columns + gap * (columns - 1);
    chart.x.texts.forEach((_, index) => {
      let up = 0;
      let down = 0;
      chart.series.forEach((entry, series) => {
        const value = entry.values[index]!;
        if (value === null || value === 0) return;
        const base = !chart.stacked ? 0 : value > 0 ? up : down;
        if (value > 0) up += value;
        else down += value;
        const from = yOf(base);
        const to = yOf(base + value);
        // A 2px gap of surface keeps stacked segments apart.
        const inner = chart.stacked && base !== 0 && Math.abs(to - from) > 3 ? 2 : 0;
        bars.push({
          series,
          index,
          x: xs[index]! - used / 2 + (chart.stacked ? 0 : series * (barWidth + gap)),
          y: value > 0 ? to : from + inner,
          width: barWidth,
          height: Math.max(1, Math.abs(to - from) - inner),
          up: value > 0,
        });
      });
    });
  }

  return {
    width,
    height: top + plotHeight + bottom,
    plot: { left, top, width: plotWidth, height: plotHeight },
    yTicks: scale.ticks.map((tick, index) => ({ y: yOf(tick), label: yLabels[index]!, zero: tick === 0 })),
    xTicks,
    xs,
    order,
    points,
    bars,
    zeroY,
  };
}

/** Round numbers within the data's span; plain below a hundred thousand, as years are. */
function numberTicks(values: readonly number[], first: number, last: number, wanted: number) {
  if (first === last) return [{ position: first, label: String(first) }];
  const whole = values.every(Number.isInteger);
  const { ticks, step } = niceScale(first, last, wanted, whole);
  const plain = Math.max(Math.abs(first), Math.abs(last)) < 1e5;
  const format = tickFormat(ticks, step);
  return ticks
    .filter((tick) => tick >= first && tick <= last)
    .map((tick) => ({ position: tick, label: plain && step >= 1e-6 ? String(tick) : format(tick) }));
}

/** The x value the pointer means: the nearest column, or in a scatter the nearest point. */
export function nearestIndex(layout: Layout, x: number, y: number, scatter: boolean): number {
  let best = 0;
  let distance = Infinity;
  layout.xs.forEach((at, index) => {
    const d = scatter
      ? Math.min(...layout.points.map((series) => (series[index] ? Math.hypot(at - x, series[index].y - y) : Infinity)))
      : Math.abs(at - x);
    if (d < distance) {
      best = index;
      distance = d;
    }
  });
  return best;
}

/** The runs of consecutive points, left to right, that gaps part. */
export function segments(points: readonly (Point | null)[], order: readonly number[]): Point[][] {
  const runs: Point[][] = [[]];
  for (const index of order) {
    const point = points[index];
    if (point) runs.at(-1)!.push(point);
    else if (runs.at(-1)!.length > 0) runs.push([]);
  }
  return runs.filter((run) => run.length > 0);
}
