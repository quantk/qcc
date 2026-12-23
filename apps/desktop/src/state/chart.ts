/**
 * The ```chart block: a small JSON format an agent writes, checked strictly, since a chart
 * drawn from misread data is worse than the source with the reason it was refused.
 */

export const CHART_TYPES = ["line", "bar", "area", "scatter"] as const;
export type ChartType = (typeof CHART_TYPES)[number];

/** As many as there are series colors. */
export const MAX_SERIES = 6;
/** Limits that keep an agent's output from hanging the window. */
export const MAX_X = 1000;
export const MAX_BARS = 100;
export const MAX_SOURCE = 100_000;
const MAX_TITLE = 200;
const MAX_NAME = 80;
const MAX_UNIT = 20;
const MAX_MAGNITUDE = 1e15;

export type XKind = "category" | "number" | "date";

export type Chart = {
  type: ChartType;
  title: string;
  stacked: boolean;
  x: {
    label: string;
    unit: string;
    kind: XKind;
    /** As written, for labels, the tooltip and the table. */
    texts: string[];
    /** Where each stands on the axis: the number, the time in ms, or the category's index. */
    positions: number[];
    /** Whether any date names a time zone; the axis then reads in UTC. */
    zoned: boolean;
  };
  y: { label: string; unit: string };
  series: { name: string; values: (number | null)[] }[];
};

export type ChartResult = { chart: Chart } | { error: string };

class Invalid extends Error {}

const fail = (message: string): never => {
  throw new Invalid(message);
};

type Fields = Record<string, unknown>;

function object(value: unknown, where: string, known: readonly string[]): Fields {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${where} must be an object`);
  const unknown = Object.keys(value as Fields).find((key) => !known.includes(key));
  if (unknown !== undefined) {
    fail(`unknown field "${unknown.slice(0, 40)}" in ${where} (allowed: ${known.join(", ")})`);
  }
  return value as Fields;
}

function text(value: unknown, where: string, max: number): string {
  if (value === undefined) return "";
  if (typeof value !== "string") return fail(`${where} must be a string`);
  if (value.length > max) fail(`${where} is longer than ${max} characters`);
  return value;
}

function finite(value: unknown, where: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return fail(`${where} must be a number`);
  if (Math.abs(value) > MAX_MAGNITUDE) fail(`${where} is too large (at most 1e15)`);
  return value;
}

const DATE = /^(\d{4})-(\d\d)(?:-(\d\d)(?:[T ](\d\d):(\d\d)(?::(\d\d)(?:\.\d{1,9})?)?(Z|[+-]\d\d:?\d\d)?)?)?$/;

/** `2026-03`, `2026-03-01` or `2026-03-01T12:30` (with a zone or not) as ms; null for anything else. */
export function parseDate(value: string): { time: number; zoned: boolean } | null {
  const match = DATE.exec(value);
  if (!match) return null;
  const [, year, month, day = "01", hour = "00", minute = "00", second = "00", zone] = match;
  const local = Date.UTC(Number(year), Number(month) - 1, Number(day), Number(hour), Number(minute), Number(second));
  // Date.UTC rolls 30 February over into March; a date that does not exist is not one.
  const back = new Date(local).toISOString();
  if (back.slice(0, 19) !== `${year}-${month}-${day}T${hour}:${minute}:${second}`) return null;
  let offset = 0;
  if (zone && zone !== "Z") {
    const digits = zone.slice(1).replace(":", "");
    offset = (zone.startsWith("-") ? -1 : 1) * (Number(digits.slice(0, 2)) * 60 + Number(digits.slice(2))) * 60_000;
  }
  return { time: local - offset, zoned: zone !== undefined };
}

function xAxis(value: unknown, type: ChartType): Chart["x"] {
  const x = object(value, "x", ["label", "unit", "values"]);
  const values = x.values;
  if (!Array.isArray(values) || values.length === 0) return fail("x.values must be a non-empty array");
  const limit = type === "bar" ? MAX_BARS : MAX_X;
  if (values.length > limit) {
    fail(`too many x values: ${values.length}, at most ${limit} for a ${type} chart`);
  }
  const label = text(x.label, "x.label", MAX_NAME);
  const unit = text(x.unit, "x.unit", MAX_UNIT);
  const indices = values.map((_, index) => index);
  if (values.every((item) => typeof item === "number")) {
    const numbers = values.map((item, index) => finite(item, `x.values[${index}]`));
    const texts = numbers.map(String);
    return type === "bar"
      ? { label, unit, kind: "category", texts, positions: indices, zoned: false }
      : { label, unit, kind: "number", texts, positions: numbers, zoned: false };
  }
  if (!values.every((item) => typeof item === "string")) {
    return fail("x.values must be all strings or all numbers");
  }
  const texts = values.map((item, index) => text(item, `x.values[${index}]`, MAX_NAME));
  const dates = texts.map(parseDate);
  if (type !== "bar" && dates.every((date) => date !== null)) {
    return {
      label,
      unit,
      kind: "date",
      texts,
      positions: dates.map((date) => date!.time),
      zoned: dates.some((date) => date!.zoned),
    };
  }
  return { label, unit, kind: "category", texts, positions: indices, zoned: false };
}

function seriesList(value: unknown, length: number): Chart["series"] {
  if (!Array.isArray(value) || value.length === 0) return fail("series must be a non-empty array");
  if (value.length > MAX_SERIES) fail(`too many series: ${value.length}, at most ${MAX_SERIES}`);
  const series = value.map((item, index) => {
    const where = `series[${index}]`;
    const fields = object(item, where, ["name", "values"]);
    const name = text(fields.name, `${where}.name`, MAX_NAME);
    if (!name && value.length > 1) fail(`${where}.name is required when there are several series`);
    const values = fields.values;
    if (!Array.isArray(values)) return fail(`${where}.values must be an array`);
    if (values.length !== length) {
      fail(`${where}.values has ${values.length} values, x.values has ${length}`);
    }
    return {
      name,
      values: values.map((point, at) => (point === null ? null : finite(point, `${where}.values[${at}]`))),
    };
  });
  if (new Set(series.map((entry) => entry.name)).size !== series.length) fail("series names must differ");
  if (series.every((entry) => entry.values.every((point) => point === null))) fail("there is no value to draw");
  return series;
}

function check(value: unknown): Chart {
  const root = object(value, "the chart", ["type", "title", "x", "y", "series", "stacked"]);
  const type = CHART_TYPES.find((name) => name === root.type) ?? fail(`type must be one of ${CHART_TYPES.join(", ")}`);
  if (root.stacked !== undefined) {
    if (type !== "bar") fail("stacked is only for bar charts");
    if (typeof root.stacked !== "boolean") fail("stacked must be true or false");
  }
  const x = xAxis(root.x, type);
  const y = root.y === undefined ? {} : object(root.y, "y", ["label", "unit"]);
  return {
    type,
    title: text(root.title, "title", MAX_TITLE),
    stacked: root.stacked === true,
    x,
    y: { label: text(y.label, "y.label", MAX_NAME), unit: text(y.unit, "y.unit", MAX_UNIT) },
    series: seriesList(root.series, x.texts.length),
  };
}

export function parseChart(source: string): ChartResult {
  if (source.length > MAX_SOURCE) return { error: `the block is longer than ${MAX_SOURCE} characters` };
  let value: unknown;
  try {
    value = JSON.parse(source);
  } catch (error) {
    return { error: `not valid JSON: ${error instanceof Error ? error.message : String(error)}` };
  }
  try {
    return { chart: check(value) };
  } catch (error) {
    if (error instanceof Invalid) return { error: error.message };
    throw error;
  }
}

/**
 * Whether the fenced block that `markdown` holds has its closing fence; without one, at the
 * end of a reply still streaming, there is more to come.
 */
export function isFenceClosed(markdown: string): boolean {
  // A block in a quote or a list item carries its prefix on every line.
  const lines = markdown.trimEnd().split("\n").map((line) => line.replace(/^[\s>]*/, ""));
  const open = /(`{3,}|~{3,})/.exec(lines[0] ?? "")?.[1];
  const last = lines.at(-1)!;
  return !!open && lines.length > 1 && last.length >= open.length && last === open[0]!.repeat(last.length);
}

/** A unit after a number: `12 ms`, but `12%`. */
export function withUnit(value: string, unit: string): string {
  if (!unit) return value;
  return unit === "%" || unit === "°" ? `${value}${unit}` : `${value} ${unit}`;
}

/** A value exactly as given, grouped by thousands. */
export function exactValue(value: number | null): string {
  if (value === null) return "—";
  if (value !== 0 && Math.abs(value) < 1e-6) return String(value);
  return value.toLocaleString("en-US", { maximumSignificantDigits: 17 });
}

/** `Latency, ms`, or whichever of the two there is. */
export const axisTitle = (label: string, unit: string) => [label, unit].filter(Boolean).join(", ");
