import { mkdir, mkdtemp, readdir, rm, symlink, writeFile } from "node:fs/promises";
import { request, type IncomingHttpHeaders } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { FileServers, TOKEN_HEADER, contentType, parsePath, parseRange, type Project } from "./fileServers.cjs";

let base: string;
let folder: string;
let servers: FileServers;
/** By thread, the paths git ignores; the folder of a thread is `folders[thread]`. */
let ignored: Set<string>;
let folders: Record<string, string>;

async function put(path: string, text: string | Buffer = path): Promise<void> {
  await mkdir(dirname(join(base, path)), { recursive: true });
  await writeFile(join(base, path), text);
}

/** As the daemon lists a folder: everything but `.git`, what is ignored and what is under it marked. */
const project: Project = {
  folder: async (thread) => folders[thread] ?? Promise.reject(new Error("no such thread")),
  list: async (thread, path) => {
    const names = await readdir(join(folders[thread]!, path));
    const under = (each: string) => [...ignored].some((rule) => each === rule || each.startsWith(`${rule}/`));
    return { entries: names.filter((name) => name !== ".git").map((name) => ({ name, ignored: under(path ? `${path}/${name}` : name) })) };
  },
};

beforeEach(async () => {
  base = await mkdtemp(join(tmpdir(), "qcc-files-"));
  folder = join(base, "work");
  folders = { t1: folder };
  ignored = new Set(["node_modules", "dist", "local.txt"]);
  await put("work/index.html", "<title>home</title>");
  await put("work/style.css", "body {}");
  await put("work/app.js", "root");
  await put("work/.env", "TOKEN=1");
  await put("work/.git/config", "[core]");
  await put("work/server.key", "key");
  await put("work/prod.env", "TOKEN=2");
  await put("work/local.txt", "ignored");
  await put("work/dist/index.html", "built");
  await put("work/dist/assets/a.js", "asset");
  await put("work/dist/.secret", "hidden");
  await put("work/node_modules/lib/index.js", "lib");
  await put("work/site/index.html", "<title>site</title>");
  await put("work/site/own.js", "site's");
  await put("work/site/img/dot.svg", "<svg/>");
  await put("work/имя с пробелом.txt", "name");
  await put("outside/secret.txt", "outside");
  await symlink(join(base, "outside"), join(folder, "out"));
  await symlink(join(base, "outside/secret.txt"), join(folder, "secret-link.txt"));
  await symlink(join(folder, ".env"), join(folder, "env-link.txt"));
  await symlink(join(folder, "app.js"), join(folder, "app-link.js"));
  servers = new FileServers(project, join(base, "home"));
});

afterEach(async () => {
  servers.close();
  await rm(base, { recursive: true, force: true });
});

type Answer = { status: number; headers: IncomingHttpHeaders; body: string };
type Options = { method?: string; headers?: Record<string, string>; token?: boolean };

/** Sends the path as it is written: `fetch` would tidy it, and would not let `Host` be set. */
function get(origin: string, path: string, { method = "GET", headers = {}, token = true }: Options = {}): Promise<Answer> {
  const { hostname, port } = new URL(origin);
  const all = { ...(token ? servers.headers(origin) : {}), ...headers };
  return new Promise((done, fail) => {
    request({ host: hostname, port, path, method, headers: all }, (response) => {
      let body = "";
      response.setEncoding("utf8");
      response.on("data", (chunk: string) => (body += chunk));
      response.on("end", () => done({ status: response.statusCode!, headers: response.headers, body }));
    })
      .on("error", fail)
      .end();
  });
}

const status = async (origin: string, path: string, options?: Options) => (await get(origin, path, options)).status;
const serve = (file = "index.html", thread = "t1") => servers.serve(thread, file);

describe("what is served", () => {
  it("serves the thread's folder on 127.0.0.1 at a port of its own, without the token in the address", async () => {
    const { url, origin } = await serve();
    expect(url).toBe(`${origin}/index.html`);
    expect(origin).toMatch(/^http:\/\/127\.0\.0\.1:\d+$/);
    const token = servers.headers(url)[TOKEN_HEADER]!;
    expect(token.length).toBeGreaterThan(40);
    expect(url).not.toContain(token);
    expect((await get(origin, "/")).body).toBe("<title>home</title>");
    expect((await get(origin, "/app.js?v=2")).body).toBe("root");
    expect((await get(origin, "/app-link.js")).body).toBe("root");
    expect((await get(origin, "/site/img/../own.js")).status).toBe(400);
    expect((await get(origin, "/%D0%B8%D0%BC%D1%8F%20%D1%81%20%D0%BF%D1%80%D0%BE%D0%B1%D0%B5%D0%BB%D0%BE%D0%BC.txt")).body).toBe("name");
  });

  it("writes the address of a file as the browser does", async () => {
    await put("work/a b#c?d%.html", "odd");
    const { url, origin } = await serve("a b#c?d%.html");
    expect(url).toBe(`${origin}/a%20b%23c%3Fd%25.html`);
    expect((await get(origin, new URL(url).pathname)).body).toBe("odd");
  });

  it("says what each file is, and lets nothing be guessed, kept or lent to another origin", async () => {
    const { origin } = await serve();
    const { headers } = await get(origin, "/style.css");
    expect(headers["content-type"]).toBe("text/css; charset=utf-8");
    expect(headers["content-length"]).toBe("7");
    expect(headers["x-content-type-options"]).toBe("nosniff");
    expect(headers["cache-control"]).toBe("no-store");
    expect(headers["cross-origin-resource-policy"]).toBe("same-origin");
    expect(Object.keys(headers).filter((name) => name.startsWith("access-control"))).toEqual([]);
    expect(contentType("a.MJS")).toBe("text/javascript; charset=utf-8");
    expect(contentType("a.svg")).toBe("image/svg+xml; charset=utf-8");
    expect(contentType("a.woff2")).toBe("font/woff2");
    expect(contentType("a.mp4")).toBe("video/mp4");
    expect(contentType("a.wasm")).toBe("application/wasm");
    expect(contentType("Makefile")).toBe("application/octet-stream");
  });

  it("gives parts of a file, as players of video and audio ask", async () => {
    await put("work/clip.mp4", "0123456789");
    const { origin } = await serve();
    const part = (range: string) => get(origin, "/clip.mp4", { headers: { range } });
    const middle = await part("bytes=2-4");
    expect([middle.status, middle.body, middle.headers["content-range"], middle.headers["content-length"]]).toEqual([206, "234", "bytes 2-4/10", "3"]);
    expect((await part("bytes=7-")).body).toBe("789");
    expect((await part("bytes=-3")).body).toBe("789");
    expect((await part("bytes=8-100")).body).toBe("89");
    const past = await part("bytes=10-");
    expect([past.status, past.headers["content-range"]]).toEqual([416, "bytes */10"]);
    expect((await part("bytes=0-1,4-5")).status).toBe(200);
    expect(parseRange("bytes=-0", 10)).toBe("none");
    expect(parseRange("bytes=4-2", 10)).toBeNull();
    expect(parseRange("items=1-2", 10)).toBeNull();
    await put("work/empty.txt", "");
    expect((await get(origin, "/empty.txt")).status).toBe(200);
  });

  it("answers HEAD without the file and nothing but reading", async () => {
    const { origin } = await serve();
    const head = await get(origin, "/style.css", { method: "HEAD" });
    expect([head.status, head.body, head.headers["content-length"]]).toEqual([200, "", "7"]);
    for (const method of ["POST", "PUT", "DELETE", "OPTIONS", "PATCH"]) {
      const refused = await get(origin, "/style.css", { method });
      expect([refused.status, refused.headers.allow]).toEqual([405, "GET, HEAD"]);
    }
  });

  it("lists no folder, and sends a folder's address on to its index", async () => {
    const { origin } = await serve();
    const bare = await get(origin, "/site?a=1");
    expect([bare.status, bare.headers.location]).toEqual([307, "/site/?a=1"]);
    expect((await get(origin, "/site/")).body).toBe("<title>site</title>");
    expect(await status(origin, "/site/img/")).toBe(404);
    expect(await status(origin, "/node_modules/")).toBe(404);
  });

  it("looks beside the page that asks for what a site of its own would have at the root", async () => {
    const { origin } = await serve("site/index.html");
    const asked = (path: string, referrer: string) => get(origin, path, { headers: { referer: `${origin}${referrer}` } });
    const own = await asked("/own.js", "/site/index.html");
    expect([own.status, own.headers.location]).toEqual([307, "/site/own.js"]);
    expect((await asked("/img/dot.svg", "/site/css/page.css")).headers.location).toBe("/site/img/dot.svg");
    // What is at the root comes first.
    expect((await asked("/app.js", "/site/index.html")).body).toBe("root");
    expect((await asked("/own.js", "/index.html")).status).toBe(404);
    expect((await get(origin, "/own.js")).status).toBe(404);
    expect((await get(origin, "/own.js", { headers: { referer: "http://localhost:5173/site/" } })).status).toBe(404);
  });
});

describe("what is not served", () => {
  it("answers no one without the token, and each server has its own", async () => {
    const { origin } = await serve();
    expect(await status(origin, "/index.html", { token: false })).toBe(403);
    expect(await status(origin, "/index.html", { headers: { [TOKEN_HEADER]: "x".repeat(43) } })).toBe(403);
    folders.t2 = join(base, "outside");
    const other = await serve("secret.txt", "t2");
    expect(await status(origin, "/index.html", { token: false, headers: servers.headers(other.origin) })).toBe(403);
    expect(servers.headers("http://127.0.0.1:1/")).toEqual({});
  });

  it("answers no other name than its address", async () => {
    const { origin } = await serve();
    const { port } = new URL(origin);
    for (const host of [`evil.example:${port}`, `localhost:${port}`, "127.0.0.1", `127.0.0.1.evil.example:${port}`]) {
      expect(await status(origin, "/index.html", { headers: { host } })).toBe(403);
    }
  });

  it("gives another site's page nothing of it, though the browser adds the token", async () => {
    const { origin } = await serve();
    const from = (site: string, mode: string, dest: string) =>
      status(origin, "/app.js", { headers: { "sec-fetch-site": site, "sec-fetch-mode": mode, "sec-fetch-dest": dest } });
    expect(await from("same-origin", "no-cors", "script")).toBe(200);
    expect(await from("none", "navigate", "document")).toBe(200);
    expect(await from("cross-site", "navigate", "document")).toBe(200);
    for (const site of ["cross-site", "same-site"]) {
      expect(await from(site, "no-cors", "script")).toBe(403);
      expect(await from(site, "cors", "empty")).toBe(403);
      expect(await from(site, "navigate", "iframe")).toBe(403);
    }
  });

  it("keeps back what is hidden, what holds keys and what git ignores", async () => {
    const { origin } = await serve();
    for (const path of ["/.env", "/%2Eenv", "/.git/config", "/dist/index.html", "/dist/.secret", "/server.key", "/prod.env", "/local.txt"]) {
      expect(await status(origin, path), path).toBe(404);
    }
    expect((await get(origin, "/node_modules/lib/index.js")).body).toBe("lib");
  });

  it("follows pnpm's links to what is installed, and into no other hidden folder", async () => {
    await put("work/node_modules/.pnpm/dep@1/node_modules/dep/index.js", "dep");
    await put("work/node_modules/.bin/tool", "tool");
    await symlink(join(folder, "node_modules/.pnpm/dep@1/node_modules/dep"), join(folder, "node_modules/dep"));
    const { origin } = await serve();
    expect((await get(origin, "/node_modules/dep/index.js")).body).toBe("dep");
    expect(await status(origin, "/node_modules/.bin/tool")).toBe(404);
  });

  it("is not led out of the folder by dots, their encodings or links", async () => {
    const { origin } = await serve();
    const paths = [
      "/../outside/secret.txt",
      "/%2e%2e/outside/secret.txt",
      "/..%2Foutside%2Fsecret.txt",
      "/%2E%2E%2Foutside/secret.txt",
      "/site/%2e%2e/%2e%2e/outside/secret.txt",
      "/..%5Coutside%5Csecret.txt",
      `/${encodeURIComponent(join(base, "outside/secret.txt"))}`,
      `//${join(base, "outside/secret.txt")}`,
      "/secret-link.txt",
      "/out/secret.txt",
      "/env-link.txt",
      "/index.html%00.png",
      "/%E0%A4%A",
    ];
    for (const path of paths) {
      const answer = await get(origin, path);
      expect([400, 404], path).toContain(answer.status);
      expect(answer.body, path).not.toContain("outside");
      expect(answer.body, path).not.toContain("TOKEN=");
    }
    expect(parsePath("http://127.0.0.1/x")).toBeNull();
    expect(parsePath("/a//b")).toBeNull();
    expect(parsePath("/a/b/?q")).toEqual({ segments: ["a", "b"], slash: true, query: "?q" });
  });
});

describe("a page in a folder git ignores", () => {
  it("opens that folder and nothing else of what is ignored", async () => {
    const { origin } = await serve("dist/index.html");
    expect((await get(origin, "/dist/index.html")).body).toBe("built");
    expect((await get(origin, "/dist/assets/a.js")).body).toBe("asset");
    expect(await status(origin, "/dist/.secret")).toBe(404);
    expect(await status(origin, "/local.txt")).toBe(404);
  });

  it("opens one ignored file alone", async () => {
    ignored = new Set(["report.html", "other.html"]);
    await put("work/report.html", "report");
    await put("work/other.html", "other");
    const { origin } = await serve("report.html");
    expect((await get(origin, "/report.html")).body).toBe("report");
    expect(await status(origin, "/other.html")).toBe(404);
  });
});

describe("which folder", () => {
  it("has one server for a folder, whatever thread and file ask", async () => {
    folders.t2 = folder;
    const [first, second] = await Promise.all([serve(), serve("site/index.html", "t2")]);
    expect(second.origin).toBe(first.origin);
  });

  it("serves only the file's folder for a thread that works in the home folder or above", async () => {
    const above = new FileServers(project, folder);
    await expect(above.serve("t1", "index.html")).rejects.toBe("a file right in the home folder is not served, as the whole folder would be");
    const { url, origin } = await above.serve("t1", "site/index.html");
    expect(url).toBe(`${origin}/index.html`);
    const read = (path: string) => new Promise<number>((done) => request(`${origin}${path}`, { headers: above.headers(origin) }, (response) => done(response.resume().statusCode!)).end());
    expect(await read("/own.js")).toBe(200);
    expect(await read("/app.js")).toBe(404);
    above.close();
  });

  it("refuses what is no file of the thread's folder", async () => {
    for (const file of ["/etc/hostname", "../outside/secret.txt", "secret-link.txt", "out/secret.txt", "site", "gone.html", "", ".env", "server.key"]) {
      await expect(servers.serve("t1", file), file).rejects.toBeTruthy();
    }
    await expect(servers.serve("nobody", "index.html")).rejects.toThrow("no such thread");
    folders.t3 = join(base, "gone");
    await expect(servers.serve("t3", "index.html")).rejects.toBe("the thread's folder is not there");
  });
});

describe("how long a server lives", () => {
  const alive = (origin: string) => status(origin, "/index.html").then(() => true, () => false);

  it("closes once the window, which has known of it, needs it no more", async () => {
    const { origin } = await serve();
    // The window has not said anything of it yet: its tab may be on the way.
    servers.keep([], []);
    expect(await alive(origin)).toBe(true);
    servers.keep([origin], []);
    expect(await alive(origin)).toBe(true);
    servers.keep([], []);
    expect(await alive(origin)).toBe(false);
    expect(servers.headers(origin)).toEqual({});
  });

  it("is not closed between being asked for again and the window hearing of it", async () => {
    const { origin } = await serve();
    servers.keep([origin], []);
    await serve();
    servers.keep([], []);
    expect(await alive(origin)).toBe(true);
    servers.keep([], [origin]);
    expect(await alive(origin)).toBe(false);
  });

  it("comes back at the port it had, if that is free", async () => {
    const { origin } = await serve();
    const port = Number(new URL(origin).port);
    servers.close();
    expect((await servers.serve("t1", "index.html", port)).origin).toBe(origin);
    const taken = new FileServers(project, join(base, "home"));
    const other = await taken.serve("t1", "index.html", port);
    expect(other.origin).not.toBe(origin);
    taken.close();
  });
});
