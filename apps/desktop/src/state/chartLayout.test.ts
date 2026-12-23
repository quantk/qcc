import { describe, expect, it } from "vitest";

import { niceScale } from "./axis";
import { parseChart } from "./chart";
import { chartLayout, nearestIndex, segments, tickFormat, timeTicks } from "./chartLayout";

function layout(value: object, width = 600) {
  const result = parseChart(JSON.stringify(value));
  if ("error" in result) throw new Error(result.error);
  return chartLayout(result.chart, width, 12, "en-US");
}

const bars = (values: (number | null)[][], stacked = false) => ({
  type: "bar",
  stacked,
  x: { values: values[0]!.map((_, i) => `c${i}`) },
  series: values.map((series, i) => ({ name: `s${i}`, values: series })),
});

describe("niceScale", () => {
  it("encloses the data on round ticks", () => {
    expect(niceScale(3, 97).ticks).toEqual([0, 25, 50, 75, 100]);
    expect(niceScale(-0.3, 0.3).ticks).toEqual([-0.4, -0.2, 0, 0.2, 0.4]);
    expect(niceScale(0, 3, 4, true).step).toBe(1);
  });

  it("gives a flat series room", () => {
    const flat = niceScale(5, 5);
    expect(flat.min).toBeLessThan(5);
    expect(flat.max).toBeGreaterThan(5);
    expect(niceScale(0, 0).max).toBeGreaterThan(0);
    expect(niceScale(1e15, 1e15 - 0.001).ticks.length).toBeLessThan(20);
  });
});

describe("tickFormat", () => {
  it("keeps neighbours apart", () => {
    expect([0, 0.25, 0.5].map(tickFormat([0, 0.5], 0.25))).toEqual(["0", "0.25", "0.50"]);
    expect([20_000, 25_000].map(tickFormat([0, 25_000], 2500))).toEqual(["20k", "25k"]);
    expect(tickFormat([1_000_005], 2.5)(1_000_005)).toBe("1,000,005.0");
  });
});

describe("chartLayout", () => {
  it("starts bars at zero, stacked and grouped", () => {
    const grouped = layout(bars([[5, -5], [10, 10]]));
    expect(grouped.bars).toHaveLength(4);
    for (const bar of grouped.bars) {
      expect(bar.up ? bar.y + bar.height : bar.y).toBeCloseTo(grouped.zeroY);
    }
    const stacked = layout(bars([[5, 5], [10, null]], true));
    const [low, high] = stacked.bars;
    expect(high!.x).toBe(low!.x);
    expect(high!.y + high!.height).toBeCloseTo(low!.y - 2);
  });

  it("does not force a line to zero", () => {
    const line = layout({ type: "line", x: { values: [1, 2] }, series: [{ values: [100, 104] }] });
    expect(line.yTicks[0]!.label).toBe("100");
  });

  it("slants long categories and thins them on a narrow screen", () => {
    const many = {
      type: "bar",
      x: { values: Array.from({ length: 60 }, (_, i) => `a long category name ${i}`) },
      series: [{ values: Array(60).fill(1) }],
    };
    const narrow = layout(many, 320);
    expect(narrow.xTicks[0]!.rotated).toBe(true);
    expect(narrow.xTicks.length).toBeLessThan(30);
    expect(narrow.xTicks[0]!.label.endsWith("…")).toBe(true);
    // The first label, 16 characters at 40°, stays inside the chart.
    expect(narrow.xTicks[0]!.x).toBeGreaterThan(16 * 12 * 0.6 * Math.cos((40 * Math.PI) / 180));
    for (let i = 1; i < narrow.xTicks.length; i += 1) {
      expect(narrow.xTicks[i]!.x - narrow.xTicks[i - 1]!.x).toBeGreaterThan(12);
    }
    expect(layout(bars([[1, 2]])).xTicks[0]!.rotated).toBe(false);
  });

  it("orders numbers along the axis and keeps years plain", () => {
    const line = layout({ type: "line", x: { values: [2026, 2020, 2023] }, series: [{ values: [1, 2, 3] }] });
    expect(line.order).toEqual([1, 2, 0]);
    expect(line.xTicks.map((tick) => tick.label)).toContain("2022");
    expect(line.xTicks.every((tick) => /^\d{4}$/.test(tick.label))).toBe(true);
  });

  it("finds the point under the pointer", () => {
    const scatter = layout({ type: "scatter", x: { values: [1, 1] }, series: [{ values: [0, 10] }] });
    const top = scatter.points[0]![1]!;
    expect(nearestIndex(scatter, top.x, top.y, true)).toBe(1);
  });

  it("parts a line at its gaps", () => {
    const line = layout({ type: "line", x: { values: [1, 2, 3, 4] }, series: [{ values: [1, null, 3, 4] }] });
    expect(segments(line.points[0]!, line.order).map((run) => run.length)).toEqual([1, 2]);
  });
});

describe("timeTicks", () => {
  it("ticks on calendar boundaries", () => {
    const labels = (from: number, to: number) => timeTicks(from, to, 5, "en-US").map((tick) => tick.label);
    expect(labels(Date.UTC(2026, 0, 15), Date.UTC(2026, 4, 2))).toEqual(["Feb 2026", "Mar 2026", "Apr 2026", "May 2026"]);
    expect(labels(Date.UTC(2020, 5, 1), Date.UTC(2026, 0, 1))[0]).toBe("2022");
    expect(labels(Date.UTC(2026, 0, 1), Date.UTC(2026, 0, 1, 12))).toContain("06:00");
  });
});
