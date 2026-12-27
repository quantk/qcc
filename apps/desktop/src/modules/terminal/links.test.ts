import { expect, test } from "vitest";

import { isWebAddress, pathWords, webAddresses } from "./links";

const texts = (found: { text: string }[]) => found.map(({ text }) => text);

test("web addresses end where the sentence around them goes on", () => {
  expect(texts(webAddresses("  Local:   http://localhost:5173/ (press h)"))).toEqual(["http://localhost:5173/"]);
  expect(texts(webAddresses("see https://a.dev/x_(y), or <https://b.dev/z?q=1#f>."))).toEqual(["https://a.dev/x_(y)", "https://b.dev/z?q=1#f"]);
  expect(texts(webAddresses("(https://a.dev/x)."))).toEqual(["https://a.dev/x"]);
  expect(webAddresses("javascript:alert(1) file:///etc/passwd ftp://x")).toEqual([]);
});

test("paths come with the place compilers and grep name", () => {
  expect(texts(pathWords("  --> src/main.rs:12:5"))).toContain("src/main.rs:12:5");
  expect(texts(pathWords("src/a.ts:3:const x = 1"))[0]).toBe("src/a.ts:3");
  expect(texts(pathWords("error in ./b.ts: bad"))).toContain("./b.ts");
  expect(texts(pathWords("at run (/w/c.js:10:7)"))).toContain("/w/c.js:10:7");
  expect(texts(pathWords("GET https://a.dev/lib/x.js 200"))).toEqual(["GET", "200"]);
});

test("a link a program names itself is followed only to the web", () => {
  expect(isWebAddress("https://a.dev")).toBe(true);
  for (const url of ["file:///etc/passwd", "javascript:alert(1)", "vscode://x", "https://"]) expect(isWebAddress(url)).toBe(false);
});
