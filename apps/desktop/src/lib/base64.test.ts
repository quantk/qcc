import { expect, it } from "vitest";

import { base64Bytes } from "./base64";

it("gives back every byte, padded or not", () => {
  const all = Uint8Array.from({ length: 256 }, (_, index) => index);
  for (const bytes of [all, all.subarray(0, 255), all.subarray(0, 254), all.subarray(0, 0)]) {
    expect(base64Bytes(btoa(String.fromCharCode(...bytes)))).toEqual(new Uint8Array(bytes));
  }
});
