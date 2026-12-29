import { describe, expect, it } from "vitest";

import type { Thread } from "../api/protocol.gen";
import {
  defaultProjectName,
  expandTilde,
  folderFacts,
  folderProbe,
  guessHome,
  recentFolders,
  tildePath,
} from "./folders";

const thread = (id: string, cwd: string, updated_at = 0, source_dir?: string) =>
  ({ id, cwd, updated_at, environment: source_dir ? { source_dir } : null }) as unknown as Thread;

describe("home", () => {
  it("is guessed from where most paths are", () => {
    expect(guessHome(["/home/ann/a", "/home/ann/b", "/home/bob/c", "/srv/x"])).toBe("/home/ann");
    expect(guessHome(["/Users/ann/a"])).toBe("/Users/ann");
    expect(guessHome(["/srv/x", "/homework/y"])).toBeNull();
  });

  it("is shown and typed as ~", () => {
    expect(tildePath("/home/ann/src/app", "/home/ann")).toBe("~/src/app");
    expect(tildePath("/home/ann", "/home/ann")).toBe("~");
    expect(tildePath("/home/anna/x", "/home/ann")).toBe("/home/anna/x");
    expect(tildePath("/home/ann/x", null)).toBe("/home/ann/x");
    expect(expandTilde("~/src", "/home/ann")).toBe("/home/ann/src");
    expect(expandTilde("~", "/home/ann")).toBe("/home/ann");
    expect(expandTilde("~/src", null)).toBe("~/src");
    expect(expandTilde("/abs", "/home/ann")).toBe("/abs");
  });
});

describe("recentFolders", () => {
  const byId = (...threads: Thread[]) => Object.fromEntries(threads.map((each) => [each.id, each]));
  const threads = byId(
    thread("a", "/home/ann/app", 1),
    thread("b", "/home/ann/site", 3),
    thread("c", "/home/ann/.wt/x", 5, "/home/ann/app"),
    thread("d", "/srv/data/", 2),
  );

  it("lists each directory once, latest first, the source of a copy rather than the copy", () => {
    expect(recentFolders(threads, [], "", null)).toEqual(["/home/ann/app", "/home/ann/site", "/srv/data"]);
  });

  it("leaves out folders taken and keeps those matching what is typed", () => {
    expect(recentFolders(threads, ["/home/ann/app"], "", null)).toEqual(["/home/ann/site", "/srv/data"]);
    expect(recentFolders(threads, [], "SIT", null)).toEqual(["/home/ann/site"]);
    expect(recentFolders(threads, [], "~/a", "/home/ann")).toEqual(["/home/ann/app"]);
    expect(recentFolders(threads, [], "", null, 1)).toEqual(["/home/ann/app"]);
  });

  it("does not offer what qcc cloned for a review, nor where its agents work", () => {
    const review = { ...thread("r", "/data/trees/r", 9, "/data/reviews/api-1/api.git"), review: {} } as Thread;
    const helper = { ...thread("h", "/data/trees/r/docs", 9), parent: "r" } as Thread;
    expect(recentFolders({ ...threads, ...byId(review, helper) }, [], "", null)[0]).toBe("/home/ann/app");
    expect(recentFolders(byId(review, helper), [], "", null)).toEqual([]);
  });
});

describe("defaultProjectName", () => {
  it("is the first folder's name", () => {
    expect(defaultProjectName(["/src/shop/", "/src/x"])).toBe("shop");
    expect(defaultProjectName([])).toBe("");
  });
});

describe("folder probe", () => {
  const threads = [thread("top", "/src"), thread("app", "/src/app"), thread("copy", "/wt/app", 0, "/src/app")];

  it("asks the thread highest above the folder, not one in a copy", () => {
    expect(folderProbe("/src/app/web", threads)).toEqual({
      thread: "top",
      folder: "app/web",
      gits: ["app/web/.git", "app/.git", ".git"],
    });
    expect(folderProbe("/src/", threads)).toEqual({ thread: "top", folder: ".", gits: [".git"] });
    expect(folderProbe("/src/apple", threads)?.thread).toBe("top");
    expect(folderProbe("/src/app", [threads[1]!])?.thread).toBe("app");
    expect(folderProbe("/wt/app", threads)).toBeNull();
  });

  it("reads whether the folder is there and in a repository", () => {
    const probe = folderProbe("/src/app/web", threads)!;
    expect(folderFacts(probe, [{ path: "app/web", dir: true }, { path: "app/.git", dir: true }])).toEqual({
      exists: true,
      git: true,
    });
    expect(folderFacts(probe, [{ path: "app/web", dir: true }])).toEqual({ exists: true, git: false });
    expect(folderFacts(probe, [{ path: "app/web", dir: false }])).toEqual({ exists: false, git: false });
    expect(folderFacts(probe, [])).toEqual({ exists: false, git: false });
  });
});
