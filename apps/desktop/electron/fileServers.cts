// Serves the files of a thread's folder to the in-app browser, so that a page made of several files
// works there as on a web server. The browser opens no `file://`, and it stays so.
//
// A project's folder holds secrets, and a port on 127.0.0.1 is open to every program of the machine
// and to every website in any browser. So a server answers only requests that carry its token, which
// the app adds to them in the sessions of its own browser (`guests.cts`): it is in no address, no
// cookie and no storage, where a page, a log or another server of this machine could come by it.
// What is hidden, what git ignores and what holds keys is not served at all.

import { randomBytes, timingSafeEqual } from "node:crypto";
import { constants } from "node:fs";
import { open, realpath, stat } from "node:fs/promises";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { homedir } from "node:os";
import { extname, isAbsolute, join, parse, relative, sep } from "node:path";
import { pipeline } from "node:stream/promises";

import type { ServedFile } from "./bridge.cjs";

export const TOKEN_HEADER = "x-qcc-files-token";
const HOST = "127.0.0.1";

export type Listing = { entries: readonly { name: string; ignored?: boolean }[] };

/** What the daemon knows of a thread's folder. */
export type Project = {
  folder(thread: string): Promise<string>;
  /** A folder of it as the app's Files tab has it: everything, with what git leaves out marked. */
  list(thread: string, path: string): Promise<Listing>;
};

const TYPES: Readonly<Record<string, string>> = {
  ".html": "text/html", ".htm": "text/html", ".css": "text/css", ".js": "text/javascript", ".mjs": "text/javascript",
  ".cjs": "text/javascript", ".json": "application/json", ".map": "application/json", ".webmanifest": "application/manifest+json",
  ".txt": "text/plain", ".md": "text/plain", ".csv": "text/csv", ".xml": "application/xml", ".svg": "image/svg+xml",
  ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".gif": "image/gif", ".webp": "image/webp",
  ".avif": "image/avif", ".bmp": "image/bmp", ".ico": "image/x-icon", ".woff": "font/woff", ".woff2": "font/woff2",
  ".ttf": "font/ttf", ".otf": "font/otf", ".wasm": "application/wasm", ".pdf": "application/pdf", ".mp3": "audio/mpeg",
  ".wav": "audio/wav", ".ogg": "audio/ogg", ".oga": "audio/ogg", ".flac": "audio/flac", ".m4a": "audio/mp4",
  ".mp4": "video/mp4", ".webm": "video/webm", ".ogv": "video/ogg", ".glb": "model/gltf-binary", ".gltf": "model/gltf+json",
};

export function contentType(name: string): string {
  const type = TYPES[extname(name).toLowerCase()] ?? "application/octet-stream";
  return /^text\/|json|xml|javascript/.test(type) ? `${type}; charset=utf-8` : type;
}

/** Keys and the like, which may be tracked by git and not hidden. */
const SECRET = /\.(env|pem|key|p12|pfx|jks|keystore|kdbx)$|^id_(rsa|dsa|ecdsa|ed25519)$/i;

/** The bytes a `Range` header asks for; null for all of them, `none` for a range outside the file. */
export function parseRange(header: string | undefined, size: number): { start: number; end: number } | "none" | null {
  const [, from, to] = /^bytes=(\d*)-(\d*)$/.exec(header ?? "") ?? [];
  if (from === undefined || to === undefined || (from === "" && to === "")) return null;
  if (from === "") return Number(to) === 0 || size === 0 ? "none" : { start: Math.max(0, size - Number(to)), end: size - 1 };
  const start = Number(from);
  if (start >= size) return "none";
  const end = to === "" ? size - 1 : Math.min(Number(to), size - 1);
  return end < start ? null : { start, end };
}

type Asked = { segments: string[]; slash: boolean; query: string };

/** The names a request's path goes through; null for one that no browser sends. */
export function parsePath(target: string): Asked | null {
  const at = target.indexOf("?");
  const path = at < 0 ? target : target.slice(0, at);
  if (!path.startsWith("/")) return null;
  const parts = path.slice(1).split("/");
  const slash = parts.at(-1) === "";
  if (slash) parts.pop();
  const segments: string[] = [];
  for (const part of parts) {
    let name: string;
    try {
      name = decodeURIComponent(part);
    } catch {
      return null;
    }
    if (name === "" || name === "." || name === ".." || /[/\\\0]/.test(name)) return null;
    segments.push(name);
  }
  return { segments, slash, query: at < 0 ? "" : target.slice(at) };
}

/** As Chromium writes it, so that an address can be told from another by its text. */
function pathOf(segments: readonly string[], slash = false): string {
  const url = new URL(`http://${HOST}/`);
  url.pathname = segments.map((name) => name.replace(/[%?#\\]/g, encodeURIComponent)).join("/");
  return slash && segments.length > 0 ? `${url.pathname}/` : url.pathname;
}

const isWithin = (folder: string, path: string): boolean => path === folder || path.startsWith(folder.endsWith(sep) ? folder : folder + sep);

type Found = { kind: "file"; path: string } | { kind: "folder" } | { kind: "missing" } | { kind: "refused" };

/** A thread the server's folder is in, `within` being the way there from the thread's folder. */
type Asker = { thread: string; within: readonly string[] };

class FileServer {
  private readonly token = randomBytes(32).toString("base64url");
  private readonly server: Server;
  private port = 0;
  /** The window has said that it knows of this server, so its silence about it means no tab needs it. */
  claimed = false;
  /** What git ignores and is served none the less: what holds a page the user opened. */
  private readonly granted = new Set<string>();
  /** The latest first. */
  private askers: readonly Asker[] = [];

  constructor(
    private readonly root: string,
    private readonly project: Project,
  ) {
    this.server = createServer((request, response) => {
      this.answer(request, response).catch(() => {
        if (!response.headersSent) refuse(response, 500, "qcc could not read this file");
        else response.destroy();
      });
    });
  }

  get origin(): string {
    return `http://${HOST}:${this.port}`;
  }

  /** `wanted`: the port it had before, so that saved addresses and what pages keep by origin go on. */
  async listen(wanted: number | undefined): Promise<void> {
    const on = (port: number) =>
      new Promise<void>((done, fail) => {
        this.server.once("error", fail);
        this.server.listen(port, HOST, () => {
          this.server.off("error", fail);
          done();
        });
      });
    await on(wanted ?? 0).catch(() => on(0));
    this.port = (this.server.address() as AddressInfo).port;
  }

  close(): void {
    this.server.close();
    this.server.closeAllConnections();
  }

  headers(): Record<string, string> {
    return { [TOKEN_HEADER]: this.token };
  }

  /** The address of a file the user opens. Its folder is served even if git ignores it. */
  async open(asker: Asker, segments: readonly string[]): Promise<ServedFile> {
    // Not to be closed while its address is on the way to the window.
    this.claimed = false;
    this.askers = [asker, ...this.askers.filter(({ thread }) => thread !== asker.thread)];
    // The folder itself may be in one that git ignores; then so is all of it.
    for (const [at, name] of asker.within.entries()) {
      const { entries } = await this.project.list(asker.thread, asker.within.slice(0, at).join("/"));
      if (entries.find((each) => each.name === name)?.ignored) this.granted.add("");
    }
    const real = relative(this.root, await realpath(join(this.root, ...segments))).split(sep);
    for (const path of [segments, real]) {
      const at = await this.ignoredAt(path);
      if (typeof at === "number") this.granted.add(path.slice(0, at + 1).join("/"));
    }
    if ((await this.find(segments)).kind !== "file") {
      throw "this file is not served to the browser: hidden files and keys are not";
    }
    this.claimed = false;
    return { url: this.origin + pathOf(segments), origin: this.origin };
  }

  /** A folder of the served one, as whoever of those who work there lists it. Asked every time: files come and go. */
  private async list(folder: readonly string[]): Promise<Listing> {
    let failure: unknown = "no thread works in this folder any more";
    for (const { thread, within } of this.askers) {
      try {
        return await this.project.list(thread, [...within, ...folder].join("/"));
      } catch (error) {
        failure = error;
      }
    }
    throw failure;
  }

  /**
   * Where in `segments`, a path in the served folder, the outermost name git leaves out is; null
   * for none, `unknown` for a path that is not listed.
   */
  private async ignoredAt(segments: readonly string[]): Promise<number | "unknown" | null> {
    for (const [at, name] of segments.entries()) {
      const { entries } = await this.list(segments.slice(0, at));
      const entry = entries.find((each) => each.name === name);
      if (!entry) return "unknown";
      if (entry.ignored) return at;
    }
    return null;
  }

  private async serves(segments: readonly string[]): Promise<boolean> {
    // pnpm keeps what is installed in `node_modules/.pnpm` and links to it.
    const hidden = (name: string, at: number) => name.startsWith(".") && !(name === ".pnpm" && segments[at - 1] === "node_modules");
    if (segments.some(hidden)) return false;
    if (SECRET.test(segments.at(-1) ?? "")) return false;
    const at = await this.ignoredAt(segments);
    if (at === null || this.granted.has("")) return true;
    if (at === "unknown") return false;
    // Pages import what is installed there, and it is nobody's secret.
    return segments[at] === "node_modules" || this.granted.has(segments.slice(0, at + 1).join("/"));
  }

  private async find(segments: readonly string[]): Promise<Found> {
    let real: string;
    try {
      real = await realpath(join(this.root, ...segments));
    } catch {
      return { kind: "missing" };
    }
    if (!isWithin(this.root, real)) return { kind: "refused" };
    // A link must not lend its name to what would not be served under its own.
    const own = real === this.root ? [] : relative(this.root, real).split(sep);
    if (!(await this.serves(segments)) || !(await this.serves(own))) return { kind: "refused" };
    const info = await stat(real);
    if (info.isDirectory()) return { kind: "folder" };
    return info.isFile() ? { kind: "file", path: real } : { kind: "refused" };
  }

  /**
   * A page in a folder of its own may take that folder for the root of its site and ask for
   * `/app.js`. What is not at the root is looked for where the page that asks stands, and above.
   */
  private async nearReferrer(segments: readonly string[], referrer: string | undefined): Promise<string[] | null> {
    if (!referrer?.startsWith(`${this.origin}/`)) return null;
    const from = parsePath(new URL(referrer).pathname);
    if (!from) return null;
    const folder = from.slash ? from.segments : from.segments.slice(0, -1);
    for (let depth = folder.length; depth > 0; depth--) {
      const there = [...folder.slice(0, depth), ...segments];
      const found = await this.find(there);
      if (found.kind === "file" || (found.kind === "folder" && (await this.find([...there, "index.html"])).kind === "file")) return there;
    }
    return null;
  }

  private carriesToken(request: IncomingMessage): boolean {
    const given = Buffer.from(String(request.headers[TOKEN_HEADER] ?? ""));
    const own = Buffer.from(this.token);
    return given.length === own.length && timingSafeEqual(given, own);
  }

  private async answer(request: IncomingMessage, response: ServerResponse): Promise<void> {
    response.setHeader("X-Content-Type-Options", "nosniff");
    response.setHeader("Cache-Control", "no-store");
    response.setHeader("Cross-Origin-Resource-Policy", "same-origin");
    // A name made to resolve to 127.0.0.1 would let a website read this server as its own.
    if (request.headers.host !== `${HOST}:${this.port}`) return refuse(response, 403, "not the address of this server");
    if (!this.carriesToken(request)) {
      return refuse(response, 403, "qcc serves these files to its own browser only (`qcc browser`); elsewhere read them from disk");
    }
    // The app's browser adds the token to every request, so one that another site's page makes is
    // told apart here. To come to a page is harmless: the other site learns nothing of it.
    const site = request.headers["sec-fetch-site"];
    const visit = request.headers["sec-fetch-mode"] === "navigate" && request.headers["sec-fetch-dest"] === "document";
    if (site !== undefined && site !== "same-origin" && site !== "none" && !visit) {
      return refuse(response, 403, "another site may not load this file");
    }
    if (request.method !== "GET" && request.method !== "HEAD") {
      response.setHeader("Allow", "GET, HEAD");
      return refuse(response, 405, "files can only be read");
    }
    const asked = parsePath(request.url ?? "");
    if (!asked) return refuse(response, 400, "not a path");
    let segments = asked.segments;
    let found = await this.find(segments);
    if (found.kind === "folder") {
      if (!asked.slash && segments.length > 0) return redirect(response, pathOf(segments, true) + asked.query);
      found = await this.find([...segments, "index.html"]);
      if (found.kind === "file") segments = [...segments, "index.html"];
    }
    if (found.kind === "missing") {
      const there = await this.nearReferrer(asked.segments, request.headers.referer);
      // Sent there rather than answered here, so that what the file names is found beside it.
      if (there) return redirect(response, pathOf(there, asked.slash) + asked.query);
    }
    if (found.kind !== "file") {
      return refuse(response, 404, "not found (hidden files, keys and what git ignores are not served)");
    }
    await send(request, response, found.path, contentType(segments.at(-1)!));
  }
}

function refuse(response: ServerResponse, status: number, message: string): void {
  response.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" });
  response.end(`${message}\n`);
}

function redirect(response: ServerResponse, to: string): void {
  response.writeHead(307, { Location: to });
  response.end();
}

async function send(request: IncomingMessage, response: ServerResponse, path: string, type: string): Promise<void> {
  // `path` has no link in it: should one have taken its place since, it is not followed.
  const file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const info = await file.stat();
    if (!info.isFile()) return refuse(response, 404, "not found");
    const range = request.method === "GET" ? parseRange(request.headers.range, info.size) : null;
    response.setHeader("Accept-Ranges", "bytes");
    if (range === "none") {
      response.setHeader("Content-Range", `bytes */${info.size}`);
      return refuse(response, 416, "no such bytes");
    }
    const { start, end } = range ?? { start: 0, end: info.size - 1 };
    if (range) response.setHeader("Content-Range", `bytes ${start}-${end}/${info.size}`);
    response.writeHead(range ? 206 : 200, { "Content-Type": type, "Content-Length": end - start + 1 });
    if (request.method === "HEAD" || end < start) return void response.end();
    // The page may stop listening midway, as a video player does when it seeks.
    await pipeline(file.createReadStream({ start, end, autoClose: false }), response).catch(() => {});
  } finally {
    await file.close();
  }
}

/** The servers there are, one for a folder. */
export class FileServers {
  private readonly servers = new Map<string, { server: FileServer; ready: Promise<void> }>();
  /** Those that listen, by their origin. */
  private readonly origins = new Map<string, FileServer>();

  constructor(
    private readonly project: Project,
    private readonly home: string = homedir(),
  ) {}

  /** `file` is relative to the thread's folder; `port` is the one its server had before. */
  async serve(thread: string, file: string, port?: number): Promise<ServedFile> {
    const names = file.split("/").filter((name) => name !== "" && name !== ".");
    if (isAbsolute(file) || names.includes("..") || names.length === 0) throw "only files of the thread's folder are served";
    const folder = await realpath(await this.project.folder(thread)).catch(() => {
      throw "the thread's folder is not there";
    });
    const real = await realpath(join(folder, ...names)).catch(() => {
      throw `${file} does not exist`;
    });
    if (!isWithin(folder, real) || !(await stat(real)).isFile()) throw `${file} is not a file of the thread's folder`;
    let root = folder;
    let within: string[] = [];
    const home = await realpath(this.home).catch(() => this.home);
    // A thread may work in the home folder or above it: that is too much to serve.
    const tooWide = (path: string) => path === parse(path).root || isWithin(path, home);
    if (tooWide(root)) {
      within = names.slice(0, -1);
      root = await realpath(join(folder, ...within));
      if (tooWide(root)) throw "a file right in the home folder is not served, as the whole folder would be";
    }
    const server = await this.at(root, port);
    return server.open({ thread, within }, names.slice(within.length));
  }

  private async at(root: string, port: number | undefined): Promise<FileServer> {
    let entry = this.servers.get(root);
    if (!entry) {
      const server = new FileServer(root, this.project);
      const ready = server.listen(port).then(() => void this.origins.set(server.origin, server));
      entry = { server, ready };
      this.servers.set(root, entry);
      ready.catch(() => this.servers.delete(root));
    }
    await entry.ready;
    return entry.server;
  }

  /** What the app's browser adds to a request for `url`. */
  headers(url: string): Record<string, string> {
    return (URL.canParse(url) && this.origins.get(new URL(url).origin)?.headers()) || {};
  }

  /**
   * The window names the origins its tabs need, and in `seen` those it has just been given. A server
   * it knows of and does not name is closed.
   */
  keep(origins: readonly string[], seen: readonly string[]): void {
    for (const [root, { server }] of this.servers) {
      if (!this.origins.has(server.origin)) continue;
      const needed = origins.includes(server.origin);
      if (needed || seen.includes(server.origin)) server.claimed = true;
      if (needed || !server.claimed) continue;
      this.servers.delete(root);
      this.origins.delete(server.origin);
      server.close();
    }
  }

  close(): void {
    for (const { server } of this.servers.values()) server.close();
    this.servers.clear();
    this.origins.clear();
  }
}
