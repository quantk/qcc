import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Permissions, isFree } from "./permissions.cjs";
import { EACH_PROJECT } from "./shared.mjs";

const at = (thread: string, project: string, profile = EACH_PROJECT) => ({ thread, project, profile });

let dir: string;
let file: string;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "qcc-sites-"));
  file = join(dir, "profile", "browser-permissions.json");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

describe("sites", () => {
  it("lets agents use this machine's pages freely and no others", () => {
    for (const url of ["http://localhost:5173/a", "http://127.0.0.1/", "http://[::1]:3000/", "https://app.localhost/", "about:blank", ""]) {
      expect(isFree(url), url).toBe(true);
    }
    for (const url of ["https://gitlab.com/", "http://192.168.1.5/", "http://localhost.evil.com/", "http://127.0.0.1.nip.io/", "file:///etc/passwd", "data:text/html,x", "nonsense"]) {
      expect(isFree(url), url).toBe(false);
    }
  });

  it("allows an origin, not its neighbours", () => {
    const sites = new Permissions(file);
    sites.allow(at("t1", "p1"), "https://gitlab.com", "thread");
    expect(sites.allows(at("t1", "p1"), "https://gitlab.com/a?b")).toBe(true);
    for (const url of ["http://gitlab.com/", "https://gitlab.com:8443/", "https://docs.gitlab.com/", "https://gitlab.com.evil.io/", "https://evil.io/https://gitlab.com/", "https://gitlab.com@evil.io/"]) {
      expect(sites.allows(at("t1", "p1"), url), url).toBe(false);
    }
    expect(sites.allows(at("t2", "p1"), "https://gitlab.com/")).toBe(false);
  });

  it("follows a site to TLS on the same host, never away from it", () => {
    const sites = new Permissions(file);
    sites.allow(at("t1", "p1"), "http://example.com", "thread");
    expect(sites.allows(at("t1", "p1"), "https://example.com/")).toBe(true);
    expect(sites.allows(at("t1", "p1"), "https://www.example.com/")).toBe(false);
    sites.allow(at("t1", "p1"), "http://10.0.0.1:8080", "thread");
    expect(sites.allows(at("t1", "p1"), "https://10.0.0.1:8080/")).toBe(false);
  });

  it("remembers for a project what was allowed for good, and forgets what is taken back", () => {
    const first = new Permissions(file);
    first.allow(at("t1", "p1"), "https://gitlab.com", "always");
    first.allow(at("t1", "p1"), "https://once.com", "thread");
    expect(statSync(file).mode & 0o077).toBe(0);
    expect(readFileSync(file, "utf8")).not.toContain("once.com");

    const second = new Permissions(file);
    expect(second.allows(at("t9", "p1"), "https://gitlab.com/")).toBe(true);
    expect(second.allows(at("t9", "p2"), "https://gitlab.com/")).toBe(false);
    expect(second.allows(at("t1", "p1"), "https://once.com/")).toBe(false);
    expect(first.list(at("t1", "p1"))).toEqual([
      { site: "https://gitlab.com", scope: "always" },
      { site: "https://once.com", scope: "thread" },
    ]);
    second.revoke(at("t9", "p1"), { site: "https://gitlab.com", scope: "always" });
    expect(second.allows(at("t9", "p1"), "https://gitlab.com/")).toBe(false);
    expect(new Permissions(file).list(at("t9", "p1"))).toEqual([]);
  });

  it("allows nothing from a file it cannot make sense of", () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    const broken = join(dir, "broken.json");
    writeFileSync(broken, "{");
    expect(new Permissions(broken).allows(at("t", "p"), "https://a.com/")).toBe(false);
    writeFileSync(broken, JSON.stringify({ always: { p: { [EACH_PROJECT]: ["https://a.com", "https://b.com/path", "*", 5] } } }));
    expect(new Permissions(broken).list(at("t", "p"))).toEqual([{ site: "https://a.com", scope: "always" }]);
    quiet.mockRestore();
  });

  it("binds what is allowed to the project and the profile it was said in", () => {
    const sites = new Permissions(file);
    sites.allow(at("t1", "p1", "aa"), "https://gitlab.com", "always");
    sites.allow(at("t1", "p1", "aa"), "https://once.com", "thread");
    expect(sites.allows(at("t2", "p1", "aa"), "https://gitlab.com/")).toBe(true);
    for (const other of [at("t1", "p1"), at("t1", "p1", "bb"), at("t1", "p2", "aa")]) {
      expect(sites.allows(other, "https://gitlab.com/"), JSON.stringify(other)).toBe(false);
    }
    expect(sites.allows(at("t1", "p1", "aa"), "https://once.com/")).toBe(true);
    for (const other of [at("t1", "p1"), at("t1", "p1", "bb"), at("t2", "p1", "aa")]) {
      expect(sites.allows(other, "https://once.com/"), JSON.stringify(other)).toBe(false);
    }
  });

  it("ignores a project whose sites are not listed by profile", () => {
    mkdirSync(join(dir, "profile"));
    const always = { p1: ["https://a.com"], p2: [["https://a.com"]], p3: "https://a.com", p4: { [EACH_PROJECT]: ["https://b.com"] } };
    writeFileSync(file, JSON.stringify({ always }));
    expect(new Permissions(file).listAll()).toEqual([{ site: "https://b.com", project: "p4", profile: EACH_PROJECT }]);
  });

  it("forgets a removed profile and nothing else", () => {
    const sites = new Permissions(file);
    for (const profile of ["aa", "bb"]) for (const scope of ["always", "thread"] as const) sites.allow(at("t1", "p1", profile), `https://${scope}.com`, scope);
    sites.forget("aa");
    expect(sites.list(at("t1", "p1", "aa"))).toEqual([]);
    expect(sites.list(at("t1", "p1", "bb"))).toHaveLength(2);
    expect(new Permissions(file).listAll()).toEqual([{ site: "https://always.com", project: "p1", profile: "bb" }]);
  });
});
