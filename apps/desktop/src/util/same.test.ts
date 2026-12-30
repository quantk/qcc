import { expect, it } from "vitest";

import { readsSame } from "./same";

it("compares what is in the values", () => {
  const one = { id: "a", lines: [{ new: 1, text: "x" }], none: null };
  expect(readsSame(one, structuredClone(one))).toBe(true);
  expect(readsSame(one, { ...one, lines: [{ new: 2, text: "x" }] })).toBe(false);
  expect(readsSame(one, { ...one, lines: [] })).toBe(false);
  expect(readsSame({ a: undefined }, { b: undefined })).toBe(false);
  expect(readsSame([], {})).toBe(false);
  expect(readsSame(null, {})).toBe(false);
});
