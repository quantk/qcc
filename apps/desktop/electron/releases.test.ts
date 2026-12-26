import { expect, it, vi } from "vitest";

import { latestRelease } from "./releases.cjs";

it("asks GitHub, saying who asks, and passes the answer on", async () => {
  const request = vi.fn(async () => Response.json({ tag_name: "v1.0.0" }));
  await expect(latestRelease("0.9.0", request)).resolves.toEqual({ tag_name: "v1.0.0" });
  const [url, options] = request.mock.calls[0] as unknown as [string, { headers: Record<string, string> }];
  expect(url).toBe("https://api.github.com/repos/quantk/qcc/releases/latest");
  expect(options.headers["user-agent"]).toBe("qcc-desktop/0.9.0");
});

it("refuses a failure and an answer too large", async () => {
  await expect(latestRelease("1", async () => new Response("", { status: 403 }))).rejects.toThrow("403");
  await expect(latestRelease("1", async () => new Response("x".repeat(2 << 20)))).rejects.toThrow("too large");
});
