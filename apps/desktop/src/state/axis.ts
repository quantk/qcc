/** Round divisions of a value axis, shared by the app's charts. */

export type NiceScale = { min: number; max: number; step: number; ticks: number[] };

/** The smallest of 1, 2, 2.5, 5 and 10 times a power of ten that is at least `rough`. */
export function niceStep(rough: number): number {
  const power = 10 ** Math.floor(Math.log10(rough));
  return [1, 2, 2.5, 5, 10].map((factor) => factor * power).find((candidate) => candidate >= rough * (1 - 1e-9))!;
}

/** Ticks on round numbers that enclose `low`…`high`, in about `lines` steps. */
export function niceScale(low: number, high: number, lines = 4, whole = false): NiceScale {
  // A flat series (or one flat to within float noise) still needs a span to stand in.
  if (high - low <= Math.max(Math.abs(low), Math.abs(high)) * 1e-9) {
    const pad = Math.abs(low) / 2 || 1;
    return niceScale(low - pad, high + pad, lines, whole);
  }
  let step = niceStep((high - low) / lines);
  // Counts do not take halves.
  if (whole) step = step < 1 ? 1 : Number.isInteger(step) ? step : step * 2;
  const first = Math.floor(low / step + 1e-9);
  const last = Math.ceil(high / step - 1e-9);
  // Multiples of the step, not a running sum, so errors do not pile up.
  const ticks = Array.from({ length: last - first + 1 }, (_, index) => Number(((first + index) * step).toPrecision(12)));
  return { min: ticks[0]!, max: ticks.at(-1)!, step, ticks };
}
