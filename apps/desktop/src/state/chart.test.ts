import { describe, expect, it } from "vitest";

import { type Chart, MAX_BARS, MAX_SOURCE, MAX_X, exactValue, isFenceClosed, parseChart, parseDate, withUnit } from "./chart";

const source = (patch: object = {}) =>
  JSON.stringify({ type: "line", x: { values: ["a", "b", "c"] }, series: [{ values: [1, null, 3] }], ...patch });

function chart(patch: object = {}): Chart {
  const result = parseChart(source(patch));
  if ("error" in result) throw new Error(result.error);
  return result.chart;
}

function error(text: string): string {
  const result = parseChart(text);
  return "error" in result ? result.error : "";
}

describe("parseChart", () => {
  it("reads categories, gaps and defaults", () => {
    const read = chart();
    expect(read.x.kind).toBe("category");
    expect(read.x.positions).toEqual([0, 1, 2]);
    expect(read.series[0]!.values).toEqual([1, null, 3]);
    expect(read.stacked).toBe(false);
  });

  it("tells numbers and dates apart, except on bars", () => {
    expect(chart({ x: { values: [10, 20, 40] } }).x).toMatchObject({ kind: "number", positions: [10, 20, 40] });
    const dates = { values: ["2026-01-01", "2026-01-02", "2026-02-01"] };
    expect(chart({ x: dates }).x).toMatchObject({ kind: "date", zoned: false });
    expect(chart({ type: "bar", x: dates }).x.kind).toBe("category");
    expect(chart({ x: { values: ["2026-01-01", "today", "2026-02-01"] } }).x.kind).toBe("category");
  });

  it.each([
    ["{", "not valid JSON"],
    ["[]", "the chart must be an object"],
    [source({ type: "pie" }), "type must be one of"],
    [source({ colour: "red" }), 'unknown field "colour" in the chart'],
    [source({ x: { values: [1, 2, 3], format: "d" } }), 'unknown field "format" in x'],
    [source({ series: [{ values: [1, 2, 3], color: "red" }] }), 'unknown field "color" in series[0]'],
    [source({ stacked: true }), "stacked is only for bar charts"],
    [source({ x: { values: ["a", 1, "c"] } }), "all strings or all numbers"],
    [source({ series: [{ values: [1, 2] }] }), "series[0].values has 2 values, x.values has 3"],
    [source({ series: [{ values: [1, "2", 3] }] }), "series[0].values[1] must be a number"],
    [source({ series: [{ values: [null, null, null] }] }), "no value to draw"],
    [source({ series: [{ values: [1, 2, 3] }, { values: [1, 2, 3] }] }), "name is required"],
    [source({ series: Array.from({ length: 7 }, (_, i) => ({ name: `${i}`, values: [1, 2, 3] })) }), "too many series"],
  ])("refuses %s", (text, message) => {
    expect(error(text)).toContain(message);
  });

  it("refuses what is too big to draw", () => {
    const big = (type: string, n: number) =>
      source({ type, x: { values: Array(n).fill(1) }, series: [{ values: Array(n).fill(1) }] });
    expect(error(big("line", MAX_X + 1))).toContain("too many x values");
    expect(error(big("bar", MAX_BARS + 1))).toContain("too many x values");
    expect(error(big("line", MAX_X))).toBe("");
    expect(error(" ".repeat(MAX_SOURCE + 1))).toContain("longer than");
    expect(error('{"type":"line","x":{"values":[1]},"series":[{"values":[1e999]}]}')).toContain("must be a number");
  });
});

describe("parseDate", () => {
  it("takes months, days, times and zones, and no date that is not one", () => {
    expect(parseDate("2026-03")).toEqual({ time: Date.UTC(2026, 2, 1), zoned: false });
    expect(parseDate("2026-03-01T12:30")?.time).toBe(Date.UTC(2026, 2, 1, 12, 30));
    expect(parseDate("2026-03-01T12:30:00+03:00")).toEqual({ time: Date.UTC(2026, 2, 1, 9, 30), zoned: true });
    expect(parseDate("2026-02-30")).toBeNull();
    expect(parseDate("v2")).toBeNull();
  });
});

describe("isFenceClosed", () => {
  it("sees whether the closing fence has arrived", () => {
    expect(isFenceClosed('```chart\n{"a":1}\n```')).toBe(true);
    expect(isFenceClosed("> ```chart\n> {}\n> ```")).toBe(true);
    expect(isFenceClosed("````chart\n{}\n```")).toBe(false);
    expect(isFenceClosed('```chart\n{"a":')).toBe(false);
    expect(isFenceClosed("```chart")).toBe(false);
    expect(isFenceClosed("~~~chart\n```")).toBe(false);
  });
});

describe("values", () => {
  it("are written whole, with their units", () => {
    expect(exactValue(1234567.891)).toBe("1,234,567.891");
    expect(exactValue(null)).toBe("—");
    expect(exactValue(1e-9)).toBe("1e-9");
    expect(withUnit("12", "ms")).toBe("12 ms");
    expect(withUnit("12", "%")).toBe("12%");
  });
});
