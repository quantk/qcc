// Which sites agents may use in the in-app browser. The answers come from the window's page only:
// neither the daemon nor the CLI has a way to give one, and they are kept apart from the settings
// agents can change. An agent with a shell could still edit the file: this keeps agents from
// mistakes and from what a page talks them into, not from a hostile process of the same user.

import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

import type { AllowedSite, SiteAnswer, SitePermission } from "./bridge.cjs";
import { cookieJar, isLoopbackHost } from "./shared.mjs";

/** `https://example.com`, `http://192.168.1.5:8080`; null for what is no site, such as `about:blank`. */
export function siteOf(url: string): string | null {
  if (!URL.canParse(url)) return null;
  const { protocol, origin } = new URL(url);
  return protocol === "http:" || protocol === "https:" ? origin : null;
}

/** This machine's own pages, and a blank one. */
export function isFree(url: string): boolean {
  if (url === "" || url === "about:blank") return true;
  const site = siteOf(url);
  return site !== null && isLoopbackHost(new URL(site).hostname);
}

/** The site itself, or the same host over TLS: sites send who comes without it there. */
function covers(allowed: string, site: string): boolean {
  return allowed === site || (allowed.startsWith("http://") && !/:\d+$/.test(allowed) && site === allowed.replace("http:", "https:"));
}

/** Whose cookies an agent would use. What is allowed holds for these and no others. */
export type Place = { thread: string; project: string; profile: string };

export const samePlace = (a: Place, b: Place): boolean => a.thread === b.thread && a.project === b.project && a.profile === b.profile;

/** By project, then by profile. */
type Rules = Record<string, Record<string, string[]>>;

const sitesOf = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((site): site is string => typeof site === "string" && siteOf(site) === site) : [];

function parse(text: string): Rules {
  const { always } = JSON.parse(text) as { always?: unknown };
  const rules: Rules = {};
  if (!always || typeof always !== "object") return rules;
  for (const [project, profiles] of Object.entries(always)) {
    if (!profiles || typeof profiles !== "object" || Array.isArray(profiles)) continue;
    for (const [profile, sites] of Object.entries(profiles)) {
      const known = sitesOf(sites);
      if (known.length > 0) rules[project] = { ...rules[project], [profile]: known };
    }
  }
  return rules;
}

/** Threads are few and close with the app, so theirs are kept by name. */
const threadKey = ({ thread, project, profile }: Place): string => JSON.stringify([thread, cookieJar(profile, project)]);

export class Permissions {
  private always: Rules = {};
  /** Until the app closes. */
  private readonly threads = new Map<string, Set<string>>();

  constructor(private readonly file: string) {
    try {
      this.always = parse(readFileSync(file, "utf8"));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") console.error(`${file} is not readable, no site is allowed:`, error);
    }
  }

  private kept({ project, profile }: Pick<Place, "project" | "profile">): readonly string[] {
    const own = Object.hasOwn(this.always, project) ? this.always[project]! : {};
    return Object.hasOwn(own, profile) ? own[profile]! : [];
  }

  allows(place: Place, url: string): boolean {
    if (isFree(url)) return true;
    const site = siteOf(url);
    if (site === null) return false;
    return [...this.kept(place), ...(this.threads.get(threadKey(place)) ?? [])].some((allowed) => covers(allowed, site));
  }

  allow(place: Place, site: string, answer: Exclude<SiteAnswer, "deny">): void {
    if (siteOf(site) !== site) throw `not a site: ${site}`;
    if (answer === "thread") {
      this.threads.set(threadKey(place), new Set(this.threads.get(threadKey(place))).add(site));
      return;
    }
    this.keep(place, [...new Set([...this.kept(place), site])].sort());
  }

  /** What holds for a thread, for the user to see and take back. */
  list(place: Place): SitePermission[] {
    return [
      ...this.kept(place).map((site) => ({ site, scope: "always" as const })),
      ...[...(this.threads.get(threadKey(place)) ?? [])].sort().map((site) => ({ site, scope: "thread" as const })),
    ];
  }

  /** Everything allowed for good, in every project. */
  listAll(): AllowedSite[] {
    return Object.entries(this.always)
      .flatMap(([project, profiles]) => Object.entries(profiles).flatMap(([profile, sites]) => sites.map((site) => ({ site, project, profile }))))
      .sort((a, b) => a.site.localeCompare(b.site));
  }

  revoke(place: Place, { site, scope }: SitePermission): void {
    if (scope === "thread") this.threads.get(threadKey(place))?.delete(site);
    else this.keep(place, this.kept(place).filter((each) => each !== site));
  }

  /** A named profile is gone, and what was allowed with it. */
  forget(profile: string): void {
    for (const key of [...this.threads.keys()]) if ((JSON.parse(key) as string[])[1] === cookieJar(profile, "")) this.threads.delete(key);
    for (const project of Object.keys(this.always)) if (this.kept({ project, profile }).length > 0) this.keep({ project, profile }, []);
  }

  private keep({ project, profile }: Pick<Place, "project" | "profile">, sites: string[]): void {
    const { [project]: own = {}, ...others } = this.always;
    const { [profile]: _, ...rest } = own;
    const profiles = sites.length > 0 ? { ...rest, [profile]: sites } : rest;
    const before = this.always;
    this.always = Object.keys(profiles).length > 0 ? { ...others, [project]: profiles } : others;
    try {
      this.save();
    } catch (error) {
      this.always = before;
      throw error;
    }
  }

  private save(): void {
    mkdirSync(dirname(this.file), { recursive: true });
    const written = `${this.file}.new`;
    writeFileSync(written, `${JSON.stringify({ always: this.always }, null, 2)}\n`, { mode: 0o600 });
    renameSync(written, this.file);
  }
}
