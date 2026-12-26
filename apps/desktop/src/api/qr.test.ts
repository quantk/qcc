import { expect, it } from "vitest";

import { qrSvg } from "./qr";

it("draws a pairing link as a square SVG", async () => {
  const svg = await qrSvg("http://192.168.1.10:7470/#pair=abc");
  expect(svg).toMatch(/^<svg/);
  const [, width, height] = /viewBox="0 0 (\d+) (\d+)"/.exec(svg)!;
  expect(width).toBe(height);
});
