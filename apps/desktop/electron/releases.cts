// The latest release of qcc, for the window to offer an update. Asked from here rather than
// from the page so that the page's CSP keeps it off the network.

const LATEST_RELEASE = "https://api.github.com/repos/quantk/qcc/releases/latest";
const TIMEOUT_MS = 20_000;
/** A release's notes are in the answer; they are not meant to be large. */
const MAX_BODY_BYTES = 1 << 20;

/** GitHub's answer as it came; the window reads what it needs and judges it. */
export async function latestRelease(version: string, request: typeof fetch): Promise<unknown> {
  const response = await request(LATEST_RELEASE, {
    headers: {
      accept: "application/vnd.github+json",
      "x-github-api-version": "2022-11-28",
      // GitHub's API refuses requests without one.
      "user-agent": `qcc-desktop/${version}`,
    },
    credentials: "omit",
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!response.ok) throw new Error(`GitHub answered ${response.status}`);
  const parts: Uint8Array[] = [];
  let size = 0;
  for await (const part of response.body ?? []) {
    size += part.byteLength;
    if (size > MAX_BODY_BYTES) throw new Error("GitHub's answer is too large");
    parts.push(part);
  }
  return JSON.parse(Buffer.concat(parts).toString("utf8")) as unknown;
}
